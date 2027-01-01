//! Terminal actor: one I/O thread per terminal (ADR-0013).
//!
//! Data path: PTY reader thread → bounded channel → this actor → VT feed → [`Snapshot`]s. The actor owns the
//! [`Pty`] and only consumes output, blocking until some arrives (an idle terminal costs no wakeups). Input,
//! resize and kill go straight to the PTY through a [`PtyControl`] on the caller's thread, so input never waits
//! behind output processing and a flooding terminal only ever delays its own rendering. Terminal bytes never
//! go through the event store (AGENTS.md).

use std::fmt::Write as _;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, TryLockError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use agora_platform::{ExitStatus, Pty, PtyControl};
use agora_vt::{
    AlacrittyTerminal, Cursor, CursorShape, Margins, Modes, MouseEncoding, MouseTracking, Size,
    Style, Terminal,
};

use crate::history::HistoryCapture;

mod ended;
pub use ended::{EndedOutput, ENDED_KEEP, ENDED_MAX, ENDED_MAX_BYTES};

/// Settings for a terminal actor.
#[derive(Debug, Clone, Copy)]
pub struct TerminalOptions {
    pub size: Size,
    /// Scrollback cap in lines (memory bound only; detection reads the live screen).
    pub scrollback: usize,
}

impl Default for TerminalOptions {
    fn default() -> Self {
        Self {
            size: Size { cols: 80, rows: 24 },
            scrollback: 2000,
        }
    }
}

/// A consistent view of the terminal at one point in the output stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Increases whenever the screen may have changed. Use with [`TerminalHandle::wait_change`].
    pub seq: u64,
    pub size: Size,
    /// Live screen rows, top to bottom, trailing blanks trimmed.
    pub lines: Vec<String>,
    pub cursor: Cursor,
    pub modes: Modes,
    pub title: Option<String>,
    /// `Some` once the process has exited.
    pub exit: Option<ExitStatus>,
    /// The screen with its colours and attributes, as [`Snapshot::to_ansi`] sends it; made only for a client that subscribes
    /// (detection reads `lines` and never pays for it).
    pub repaint: Option<Vec<u8>>,
}

impl Snapshot {
    /// The screen as bytes a terminal emulator can paint (`terminal.raw` resync): every row is positioned
    /// absolutely, so the output does not depend on the client's current cursor or size, and the cursor
    /// ends where the program's cursor is. A subscriber's snapshot carries colours and attributes ([`Snapshot::repaint`]);
    /// any other is plain text.
    pub fn to_ansi(&self) -> Vec<u8> {
        if let Some(r) = &self.repaint {
            return r.clone();
        }
        let mut out = b"\x1b[0m\x1b[2J".to_vec();
        for (i, line) in self.lines.iter().enumerate() {
            out.extend_from_slice(format!("\x1b[{};1H{line}\x1b[K", i + 1).as_bytes());
        }
        out.extend_from_slice(
            format!(
                "\x1b[{};{}H{}",
                self.cursor.row.saturating_add(1),
                self.cursor.col.saturating_add(1),
                if self.cursor.visible {
                    "\x1b[?25h"
                } else {
                    "\x1b[?25l"
                }
            )
            .as_bytes(),
        );
        out
    }
}

/// Chunks a subscriber may have queued before it is marked as lagging (16 KiB each at most).
const SUBSCRIBER_QUEUE: usize = 256;

/// One item of a terminal's live output, as seen by a subscriber.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Raw bytes the process wrote, in order.
    Data(Arc<[u8]>),
    Resize(Size),
    /// The process ended; no more data follows.
    Exited(ExitStatus),
    /// This subscriber fell behind and chunks were dropped (the terminal and other subscribers are not
    /// slowed down). Call [`OutputSubscription::resync`] for a fresh snapshot and continue from there.
    Lagged,
    /// ADR-0100 Amendment A: the screen this subscriber asked for ([`Repainter::request`]), captured under the terminal's lock behind
    /// every item it already held, so all of them were applied before this screen. The reader formats it, off the lock
    /// ([`ScreenCapture::into_snapshot`]).
    Repaint(ScreenCapture),
}

/// A screen captured for one subscriber ([`Output::Repaint`]): the cells copied under the terminal's lock, formatted by
/// [`Self::into_snapshot`] after it.
///
/// Boxed, so carrying it leaves [`Output`] (and every subscriber's queue slot) as small as before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenCapture(Box<Repaint>);

impl ScreenCapture {
    /// The snapshot with its ANSI repaint, as a subscription's first screen.
    pub fn into_snapshot(self) -> Snapshot {
        self.0.into_snapshot()
    }
}

struct Subscriber {
    tx: SyncSender<Output>,
    lagged: Arc<AtomicBool>,
    /// [`OutputSubscription::closed`]: a reader that left stays listed here until the next output.
    closed: Arc<AtomicBool>,
}

/// Receiving end of [`TerminalHandle::subscribe`].
pub struct OutputSubscription {
    rx: Receiver<Output>,
    lagged: Arc<AtomicBool>,
    /// F1500: the terminal this subscription is of, not kept by it (its end still disconnects `rx`).
    terminal: Weak<Inner>,
    /// ADR-0100 Amendment A: a screen asked for ([`Repainter`]) and not yet taken: at most one waits in the queue. Set under the
    /// terminal's lock; cleared when the reader takes it, or under the lock by a resync, which empties the queue.
    pending: Arc<AtomicBool>,
    /// Set when this subscription is dropped, so a [`Repainter`] kept elsewhere can tell it is gone.
    closed: Arc<AtomicBool>,
    /// t-12083: the terminal's [`Inner::let_go`], kept here so it is still read once the terminal is gone.
    let_go: Arc<AtomicBool>,
}

impl Drop for OutputSubscription {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
    }
}

/// ADR-0100 Amendment A: asks for a fresh screen on one subscription from another thread than its reader (the control socket reads a
/// client's frames on one thread, and each subscription is pumped on its own).
/// It holds no sender of the subscription's queue (only the terminal does), so the subscription still ends when the terminal goes.
#[derive(Clone)]
pub struct Repainter {
    terminal: Weak<Inner>,
    /// Which of the terminal's subscribers is this one: the flag they share.
    lagged: Arc<AtomicBool>,
    pending: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}

impl Repainter {
    /// Queues the terminal's screen ([`Output::Repaint`]) behind what the subscription already holds, never in place of it: it is
    /// captured and queued under the lock that feeds the emulator and puts each chunk and size on every subscription, so the
    /// subscriber takes all of them before this screen. At most one waits: a request while one is queued changes nothing. A full
    /// queue marks the subscription behind, so its reader resyncs (a fresh screen instead of what was dropped, as for any subscriber
    /// that falls behind). False once the terminal or the subscription is gone.
    pub fn request(&self) -> bool {
        if self.closed.load(Ordering::Acquire) {
            return false;
        }
        let Some(inner) = self.terminal.upgrade() else {
            return false;
        };
        let mut g = inner.lock();
        let Some(at) = g
            .subscribers
            .iter()
            .position(|s| Arc::ptr_eq(&s.lagged, &self.lagged))
        else {
            // Dropped, or let go after its reader went away.
            return false;
        };
        // Behind already, or one waiting: the resync or the queued screen stands for this request.
        if self.lagged.load(Ordering::Acquire) || self.pending.load(Ordering::Acquire) {
            return true;
        }
        let (seq, exit) = (g.seq, g.exit);
        let capture = ScreenCapture(Box::new(Repaint::capture(g.term.as_mut(), seq, exit)));
        // Set before the send: the reader may take the screen as soon as it is queued, and clears the flag when it does.
        self.pending.store(true, Ordering::Release);
        match g.subscribers[at].tx.try_send(Output::Repaint(capture)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                self.pending.store(false, Ordering::Release);
                self.lagged.store(true, Ordering::Release);
                true
            }
            Err(TrySendError::Disconnected(_)) => {
                self.pending.store(false, Ordering::Release);
                false
            }
        }
    }

    /// Whether the subscription is still there to ask on.
    pub fn open(&self) -> bool {
        !self.closed.load(Ordering::Acquire) && self.terminal.strong_count() > 0
    }
}

impl OutputSubscription {
    /// Next item, or `Err(Timeout)`; `Err(Disconnected)` once the terminal is gone and drained.
    /// Reports [`Output::Lagged`] before anything newer when chunks were dropped.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<Output, RecvTimeoutError> {
        if self.lagged.load(Ordering::Acquire) {
            return Ok(Output::Lagged);
        }
        let item = self.rx.recv_timeout(timeout)?;
        if self.lagged.load(Ordering::Acquire) {
            return Ok(Output::Lagged);
        }
        if matches!(item, Output::Repaint(_)) {
            // Taken: the next request queues another.
            self.pending.store(false, Ordering::Release);
        }
        Ok(item)
    }

    /// ADR-0100 Amendment A: a handle that asks for a fresh screen on this subscription ([`Repainter::request`]).
    pub fn repainter(&self) -> Repainter {
        Repainter {
            terminal: Weak::clone(&self.terminal),
            lagged: Arc::clone(&self.lagged),
            pending: Arc::clone(&self.pending),
            closed: Arc::clone(&self.closed),
        }
    }

    /// t-12083: whether the node let go of this terminal's process (ADR-0079: it is stopping and the holder keeps the process
    /// running), so whatever ends this subscription now is that, not the process ending: a reader closes its stream rather than
    /// report an exit, and its client subscribes again, to the next node.
    pub fn let_go(&self) -> bool {
        self.let_go.load(Ordering::Acquire)
    }

    /// Whether nothing holds the terminal any more, so that [`Self::resync`] finds none.
    #[cfg(test)]
    pub(crate) fn terminal_gone(&self) -> bool {
        self.terminal.strong_count() == 0
    }

    /// [`TerminalHandle::resync`] on the terminal this subscription is of, never on another (F1500: after a restart the agent's
    /// terminal is the next process's). `None` once that terminal is gone.
    pub fn resync(&self) -> Option<Snapshot> {
        self.terminal.upgrade().map(|inner| resync_in(&inner, self))
    }
}

struct Shared {
    term: Box<dyn Terminal>,
    seq: u64,
    exit: Option<ExitStatus>,
    subscribers: Vec<Subscriber>,
    waiters: usize,
}

/// Deliver to every subscriber without ever blocking the actor: a full queue marks that subscriber as
/// lagging, a dropped receiver removes it.
fn broadcast(s: &mut Shared, out: &Output) {
    s.subscribers
        .retain(|sub| match sub.tx.try_send(out.clone()) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                sub.lagged.store(true, Ordering::Release);
                true
            }
            Err(TrySendError::Disconnected(_)) => false,
        });
}

struct Inner {
    draining: AtomicBool,
    drained: AtomicBool,
    /// t-12083: set before the node lets go of a held terminal ([`TerminalHandle::detach`], [`TerminalHandle::handoff_job`]); shared
    /// with every subscription ([`OutputSubscription::let_go`]).
    let_go: Arc<AtomicBool>,
    shared: Mutex<Shared>,
    changed: Condvar,
    /// t-16620: woken once a program has ended and its exit status is published (called outside `shared`).
    exit_wake: std::sync::OnceLock<Arc<crate::wake::SuperviseWake>>,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        // A poisoned lock only means another thread panicked; the screen data is still usable.
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn advance(&self, mut shared: MutexGuard<'_, Shared>) {
        shared.seq += 1;
        let has_waiters = shared.waiters != 0;
        drop(shared);
        if has_waiters {
            self.changed.notify_all();
        }
    }
}

fn snapshot_of(s: &Shared) -> Snapshot {
    snapshot_from(s.term.as_ref(), s.seq, s.exit)
}

fn snapshot_from(term: &dyn Terminal, seq: u64, exit: Option<ExitStatus>) -> Snapshot {
    let size = term.size();
    Snapshot {
        seq,
        size,
        lines: (0..size.rows).map(|r| term.line(r)).collect(),
        cursor: term.cursor(),
        modes: term.modes(),
        title: term.title(),
        exit,
        repaint: None,
    }
}

/// The repaint a subscriber of `term` gets (the kind 1 frame, ADR-0100): the same bytes [`TerminalHandle::subscribe`] sends, for
/// clients' tests and tools that hold an emulator rather than a running terminal.
pub fn repaint_of(term: &mut dyn Terminal) -> Vec<u8> {
    Repaint::capture(term, 0, None)
        .into_snapshot()
        .repaint
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PaintRow {
    text: String,
    /// Style changes at byte offsets in `text`.
    styles: Vec<(usize, Style)>,
    /// It continues on the next row (the terminal wrapped it; never the screen's last row): drawn to the right edge and on into the
    /// next row with no cursor move between, so the window wraps it too and can rewrap it on a resize (t-5171).
    wrapped: bool,
    /// Its first character is double-width (a wrapped row before it may end in the blank the terminal left for it).
    starts_wide: bool,
}

/// The subscriber's screen, captured at registration. Formatting the ANSI repaint only uses this owned data.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Repaint {
    snapshot: Snapshot,
    rows: Vec<PaintRow>,
    pen: Style,
    /// The scroll region, when the emulator can say (M7.10).
    margins: Option<Margins>,
}

/// `CSI ? n h` or `CSI ? n l`.
fn private_mode(out: &mut String, n: u16, on: bool) {
    let _ = write!(out, "\x1b[?{n}{}", if on { 'h' } else { 'l' });
}

fn append_mouse_modes(out: &mut String, m: &Modes) {
    for n in [1000, 1002, 1003] {
        private_mode(out, n, false);
    }
    match m.mouse_tracking {
        MouseTracking::Off => {}
        MouseTracking::Click => private_mode(out, 1000, true),
        MouseTracking::Drag => private_mode(out, 1002, true),
        MouseTracking::Motion => private_mode(out, 1003, true),
    }
    for n in [1005, 1006] {
        private_mode(out, n, false);
    }
    match m.mouse_encoding {
        MouseEncoding::Default => {}
        MouseEncoding::Utf8 => private_mode(out, 1005, true),
        MouseEncoding::Sgr => private_mode(out, 1006, true),
    }
}

/// t-13437: what a clean stop hands over of a terminal whose recording is gone (it holds what the program wrote since its start, at most
/// 1 MiB and 64 sizes, so an agent that has run for a while has none): the screen as it stands, as a window is given it ([`Repaint`]),
/// after the newest scrollback lines ([`crate::history::HistoryCapture`], none on the alternate screen), as a recording of its own.
/// Without it the next node starts from a blank screen, and an idle program has no reason to draw again. Not carried: the main screen
/// under an alternate one, and the start of an escape sequence the program was in the middle of.
fn standing_screen(term: &mut dyn Terminal) -> Option<Vec<u8>> {
    let size = term.size();
    // Check the VT01 cell budget before allocating the blank terminal.
    if usize::from(size.cols) * usize::from(size.rows) > 65_536 {
        return None;
    }
    let screen = Repaint::capture(term, 0, None).into_snapshot().repaint?;
    // The screen comes first: a recording past its cap is dropped whole, so the oldest scrollback goes until both fit.
    let room = AlacrittyTerminal::handoff_room(crate::history::HISTORY_MAX_FRAMES + 1)
        .saturating_sub(screen.len());
    let history =
        crate::history::HistoryCapture::capture(term, term.history_len()).into_frames_within(room);
    let mut fresh = AlacrittyTerminal::new_held(size, 0);
    for bytes in history.iter().chain([&screen]) {
        fresh.feed(bytes);
    }
    fresh.take_handoff()
}

/// Every mode the node's emulator tracks, as an explicit set or reset (ADR-0100 decision 1, step 4), so a window that kept modes
/// from before (a reconnect) ends with the program's. Modes the emulator does not track (mouse 9, the urxvt encoding 1015,
/// modifyOtherKeys, 47/1047) are left alone: resetting what the node cannot see could switch off what the program switched on while
/// the window watched. Origin mode (DECOM) and the scroll region are not written here but with the cursor ([`append_margins`]), since
/// both move it and cursor positions under DECOM are relative to the region. Two known gaps: xterm.js (the web window)
/// switches mouse mode 9 off on any of the 1000/1002/1003 resets, so there the repaint does end a 9 the window had; and only the
/// kitty keyboard protocol's current flags are carried, not the program's stack, so a pop after a late attach gives the window none.
fn append_modes(out: &mut String, m: &Modes) {
    append_mouse_modes(out, m);
    private_mode(out, 1004, m.focus_reporting);
    private_mode(out, 1007, m.alternate_scroll);
    private_mode(out, 2004, m.bracketed_paste);
    private_mode(out, 2031, m.scheme_reporting);
    private_mode(out, 1, m.application_cursor);
    // DECKPAM or DECKPNM.
    out.push_str(if m.application_keypad {
        "\x1b="
    } else {
        "\x1b>"
    });
    private_mode(out, 7, m.autowrap);
    out.push_str(if m.insert { "\x1b[4h" } else { "\x1b[4l" });
    out.push_str(if m.newline { "\x1b[20h" } else { "\x1b[20l" });
    // The kitty keyboard flags: pop whatever stack the window holds, then set the program's flags without a stack entry.
    let _ = write!(out, "\x1b[<32u\x1b[={};1u", m.keyboard_flags);
}

/// The scroll region and origin mode (ADR-0100, M7.10), just before the cursor: DECSTBM always, the whole screen as `CSI r` (so a
/// returning window's stale margins go, and a window of another height gets its own whole screen), then DECOM when the program has it
/// on; both home the cursor, so the cursor is written after them, and
/// under DECOM its row is relative to the top margin. Answers the cursor to write. A cursor outside the region (DECRC can leave it
/// there) cannot be addressed under DECOM, so then origin mode stays off and the row is absolute: the cursor is right, and a later
/// origin-relative move of the program lands as it would without DECOM (a pinned gap). Without margins (an emulator that cannot say)
/// both are left alone and origin mode stays off, as before.
fn append_margins(
    out: &mut String,
    margins: Option<Margins>,
    rows: u16,
    origin: bool,
    cursor: Cursor,
) -> Cursor {
    let Some(g) = margins else {
        return cursor;
    };
    // A region a window would refuse (top not above bottom: the backend can clamp one so) is written as the whole screen too.
    if (g.top == 0 && g.bottom.saturating_add(1) >= rows) || g.top >= g.bottom {
        out.push_str("\x1b[r");
    } else {
        let _ = write!(
            out,
            "\x1b[{};{}r",
            g.top.saturating_add(1),
            g.bottom.saturating_add(1)
        );
    }
    if origin && (g.top..=g.bottom).contains(&cursor.row) {
        out.push_str("\x1b[?6h");
        return Cursor {
            row: cursor.row - g.top,
            ..cursor
        };
    }
    cursor
}

/// The cursor (ADR-0100 decision 1, step 5): position, visibility and shape. The default shape is `CSI 0 SP q`, which gives the
/// window its user's own cursor back. Mode 12 (blink alone) is never written: xterm.js applies it to the window's own cursor-blink
/// setting, which would outlive the program, so a blink without a shape the program chose is not carried (a known gap); a chosen
/// shape carries its blink in DECSCUSR.
fn append_cursor(out: &mut String, c: &Cursor) {
    let _ = write!(
        out,
        "\x1b[{};{}H{}",
        c.row.saturating_add(1),
        c.col.saturating_add(1),
        if c.visible { "\x1b[?25h" } else { "\x1b[?25l" }
    );
    let shape = match c.shape {
        CursorShape::Default => 0,
        CursorShape::Block => 2,
        CursorShape::Underline => 4,
        CursorShape::Bar => 6,
    };
    if shape == 0 {
        out.push_str("\x1b[0 q");
    } else {
        // DECSCUSR: the odd value of each pair blinks.
        let _ = write!(out, "\x1b[{} q", shape - u8::from(c.blink));
    }
}

impl Repaint {
    fn capture(term: &mut dyn Terminal, seq: u64, exit: Option<ExitStatus>) -> Self {
        let margins = term.margins();
        let term: &dyn Terminal = term;
        let snapshot = snapshot_from(term, seq, exit);
        let size = snapshot.size;
        let rows = (0..size.rows)
            .map(|row| {
                let mut paint = PaintRow {
                    text: String::with_capacity(usize::from(size.cols)),
                    styles: Vec::new(),
                    wrapped: row + 1 < size.rows && term.wrapped(row),
                    starts_wide: false,
                };
                let mut current = Style::default();
                for col in 0..size.cols {
                    let Some(cell) = term.cell(row, col) else {
                        break;
                    };
                    if cell.spacer {
                        paint.starts_wide |= col == 1;
                        continue;
                    }
                    if cell.style != current {
                        paint.styles.push((paint.text.len(), cell.style));
                        current = cell.style;
                    }
                    paint.text.push(cell.ch);
                }
                // Blanks at the end of a row in the plain style are not sent: the row's erase (`ESC[0m ESC[K`) clears them anyway. A
                // window narrower than this terminal (a phone at 41 columns against 178) reflows a row padded to the full width into
                // wrapped blank lines when it shrinks, which pushed the prompt into scrollback (t-638). Blanks with a style are kept, and so
                // is a wrapped row whole: it must reach the right edge to wrap in the window.
                if current == Style::default() && !paint.wrapped {
                    let floor = paint.styles.last().map_or(0, |(at, _)| *at);
                    let kept = paint.text[floor..].trim_end_matches(' ').len();
                    paint.text.truncate(floor + kept);
                }
                paint
            })
            .collect();
        Self {
            snapshot,
            rows,
            pen: term.pen(),
            margins,
        }
    }

    /// The kind 1 repaint (ADR-0100 decision 1), in this order: the program's screen (normal or alternate), the state the drawing
    /// depends on, the drawing, the modes, the scroll region and origin mode, the cursor, the pen. Every byte is made here from the
    /// captured state; nothing is copied from the program's output.
    fn into_snapshot(mut self) -> Snapshot {
        let m = self.snapshot.modes;
        // 1. The program's screen first, so the drawing lands on it.
        let mut out = String::from(if m.alt_screen {
            "\x1b[?1049h"
        } else {
            "\x1b[?1049l"
        });
        // 2. Rows land at absolute positions (origin off), characters overwrite (insert off), from a plain pen, in ASCII (G0 is ASCII and
        // shifted in: a window left in the line-drawing set by an earlier program would draw the whole screen in it). The node does
        // not track the character sets, so this is a protective reset, not the program's state.
        // Autowrap is on while drawing, so a wrapped row continues into the next (t-5171); the program's own setting comes with the modes.
        out.push_str("\x1b[?6l\x1b[4l\x1b[0m\x1b(B\x0f\x1b[?7h");
        // The whole screen as the scroll region while drawing, when the emulator can say what the program's is (written with the
        // cursor below): a window's stale bottom margin would scroll its region where a wrapped row reaches it.
        if self.margins.is_some() {
            out.push_str("\x1b[r");
        }
        // 3. The screen, every row at an absolute position with its styles, except a row the terminal wrapped into: the row above it
        // is drawn to the right edge and the next character wraps the window's cursor onto it, so the window keeps the two as one
        // line and rewraps them when it resizes (ADR-0100 Amendment A, t-5171). A row that only ends at the right edge was not
        // wrapped and is positioned like any other, so it adds no blank row.
        out.push_str("\x1b[2J");
        let rows = self.rows;
        for (row, paint) in rows.iter().enumerate() {
            // `wrapped` is never set on the last row (capture), so a row that wraps always has one below it.
            let after_wrap = row > 0 && rows[row - 1].wrapped;
            if !after_wrap {
                let _ = write!(out, "\x1b[{};1H", row + 1);
            }
            let mut text = paint.text.as_str();
            // The terminal left the last column blank because the next row's first character is double-width and did not fit: leave
            // it out, so the window wraps that character the same way.
            if paint.wrapped && rows[row + 1].starts_wide && text.ends_with(' ') {
                text = &text[..text.len() - 1];
            }
            let mut start = 0;
            for &(offset, style) in &paint.styles {
                if offset > text.len() {
                    break;
                }
                out.push_str(&text[start..offset]);
                style.append_sgr(&mut out);
                start = offset;
            }
            out.push_str(&text[start..]);
            // A row a wrap continues onto must print something to get there (the window's cursor waits at the right edge).
            if after_wrap && text.is_empty() {
                out.push(' ');
            }
            // An erase would end the window's wait at the right edge (xterm clears its pending wrap), so a row that goes on has none:
            // it is drawn whole.
            out.push_str(if paint.wrapped {
                "\x1b[0m"
            } else {
                "\x1b[0m\x1b[K"
            });
        }
        // 4-6. Live output continues from the captured modes, scroll region, cursor and pen.
        append_modes(&mut out, &m);
        let cursor = append_margins(
            &mut out,
            self.margins,
            self.snapshot.size.rows,
            m.origin,
            self.snapshot.cursor,
        );
        append_cursor(&mut out, &cursor);
        self.pen.append_sgr(&mut out);
        self.snapshot.repaint = Some(out.into_bytes());
        self.snapshot
    }
}

/// The next [`TerminalHandle::launch`]; counts up for as long as the node process runs.
static LAUNCHES: AtomicU64 = AtomicU64::new(1);

/// Handle to a running terminal actor. Dropping it kills the process and stops the actor.
pub struct TerminalHandle {
    inner: Arc<Inner>,
    control: Option<PtyControl>,
    pid: u32,
    launch: u64,
    /// No file this process wrote is older than this (see [`Self::started`]).
    started: Option<SystemTime>,
    thread: Option<JoinHandle<()>>,
    /// ADR-0079: the process belongs to the node's terminal holder (it outlives the node).
    held: bool,
    /// #933: the generated Git configuration of this launch (ADR-0098), removed once the process is ended (fields drop after
    /// [`Drop::drop`] killed it). Only a confined launch has one: the node's own process, or (t-6584) one the holder started confined.
    launch_file: Option<crate::gitconfig::LaunchFile>,
    /// t-6584 step 5 (ADR-0160 Amendment A): the holder started this process confined (Linux), checked by the node that started it or
    /// took it up: whether its own namespaces were planned. `None`: not confined through the holder.
    held_confined: Option<bool>,
    /// t-11636 slice 4b (ADR-0160 Amendments C and D): the holder keeps this process under the node's token (Windows); its grants wait
    /// for its job's end when this handle goes ([`crate::kept::KeptAgent`]). `None`: not a kept start.
    kept: Option<Box<crate::kept::KeptAgent>>,
    /// t-11636 slice 5c: a kept agent whose take-up check failed runs on in its kept job and counts as unconfined: only the job's name,
    /// for the session ledger, so the next node start's sweep keeps its grants while the job holds its SID. Never read as confined.
    unconfined_kept: Option<crate::kept::KeptJobName>,
    /// When the process was started through `systemd-run` in a scope of its own (`agora_platform::in_own_scope`); `None` otherwise.
    scoped_at: Option<Instant>,
    /// ADR-0117: how many writes of input reached the process (a person's keys, a paste, a typed prompt), so detection can tell that
    /// someone answered a blocked agent.
    inputs: Arc<InputCount>,
    /// Writes that must not hold their caller (a typed prompt, a paste), in order, on a thread of their own ([`InputHandle::then`]).
    line: Arc<InputLine>,
    /// ADR-0118 decision 2: the token this process was given to report its own state with (`AGORA_REPORT_TOKEN`), when it was.
    report_token: Option<String>,
    /// ADR-0196: never exposed by report_token(), so no report, stand or host call can use it.
    open_only: Option<String>,
    /// ADR-0190: the host protocol version this process was started to speak, when it was started in host mode (decided at the launch,
    /// never worked out again from a cache that may have changed since).
    host_protocol: Option<u32>,
    /// ADR-0190 decision 3 (slice 4): this process was taken up from the holder after a node restart, so how it was started (host mode
    /// or not) is not known here.
    taken_up: bool,
    /// Commands installed on this process through the native Claude hooks, if selected.
    native_session_hooks: Option<Box<NativeSessionHooks>>,
    /// t-5867: where this terminal is listed for its input and size ([`Self::list_in`]); taken out of the list first when dropped.
    listed: Option<(Arc<Terminals>, TerminalKey)>,
}

struct NativeSessionHooks {
    commands: Vec<String>,
}

/// ADR-0117: how many writes of input reached a terminal's process, and when the last one did (milliseconds since [`input_epoch`], plus
/// one; 0 before any).
#[derive(Default)]
pub struct InputCount {
    writes: std::sync::atomic::AtomicU64,
    last_ms: std::sync::atomic::AtomicU64,
}

/// The instant input times are counted from (the first time it is asked for in this process).
fn input_epoch() -> Instant {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

impl InputCount {
    fn note(&self) {
        let ms = u64::try_from(input_epoch().elapsed().as_millis()).unwrap_or(u64::MAX);
        self.last_ms
            .store(ms.saturating_add(1), std::sync::atomic::Ordering::Relaxed);
        self.writes
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Test-only scripted backing for [`InputHandle`], used to deterministically hit `EnterPipeClosed`
/// on both Unix and Windows without relying on OS PTY timing or environment variables.
#[cfg(test)]
pub(crate) trait TestInputOps: Send + Sync {
    fn write_input(&self, bytes: &[u8]) -> io::Result<()>;
    fn held_child_exited(&self) -> Option<bool>;
}

/// A handle that writes input without the terminal (see [`TerminalHandle::input_handle`]); every write is counted for detection
/// (ADR-0117). It gives no way to write past the count.
#[derive(Clone)]
pub struct InputHandle {
    control: PtyControl,
    inputs: Arc<InputCount>,
    line: Arc<InputLine>,
    #[cfg(test)]
    test_ops: Option<Arc<dyn TestInputOps>>,
}

/// A terminal's writes that must not hold their caller, run in the order given on one thread at a time. A write into a terminal waits
/// until its program reads, and a terminal's input queue is small (about 1 KiB on macOS), so a typed prompt or a paste into a program
/// that is not reading would hold a shared thread (the node's tick, a window's call) until it does or ends. Each write runs on a thread
/// started when the line was idle, which ends once the line is empty again; one write after another, so two prompts never mix and a
/// prompt's Enter never lands inside the next one's text. Bounded: at most [`LINE_JOBS`] writes, or [`LINE_BYTES`] of them, not yet
/// done (the one being written counts), so a program that never reads cannot make a window or an agent that keeps sending grow the
/// node's memory; a write that does not fit is refused at once ([`LineError::Full`]). A single write into an idle line always fits.
#[derive(Default)]
pub struct InputLine {
    state: Mutex<LineState>,
    writer: Mutex<u64>,
    /// The last write that was typed ([`Wrote::Typed`]). Changed only with the writer held.
    typed: std::sync::atomic::AtomicU64,
    /// t-18075: unsent-draft tracking updated only after a successful PTY write while `writer` is held.
    draft: Mutex<DraftState>,
    /// The first characters of a text the node typed on their own, and the write they were ([`InputHandle::keep_piece`]).
    piece: Mutex<Option<(u64, String)>>,
}

impl InputLine {
    fn write_generation(&self) -> MutexGuard<'_, u64> {
        self.writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn try_writer(&self) -> Option<MutexGuard<'_, u64>> {
        match self.writer.try_lock() {
            Ok(generation) => Some(generation),
            Err(TryLockError::Poisoned(error)) => Some(error.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    // Hold the writer for one actual PTY write. Reads of the composer and delays between writes leave it free for keys.
    #[cfg(test)]
    fn write<R>(&self, action: impl FnOnce() -> R) -> R {
        self.write_as(Wrote::Typed, action)
    }

    fn draft(&self) -> MutexGuard<'_, DraftState> {
        self.draft
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Every write counts; what `wrote` says decides whether it was typed and whether a kept piece is still the last thing typed.
    #[cfg(test)]
    fn write_as<R>(&self, wrote: Wrote, action: impl FnOnce() -> R) -> R {
        let mut generation = self.write_generation();
        let before = *generation;
        *generation = generation.wrapping_add(1);
        if wrote == Wrote::Typed {
            self.typed.store(*generation, Ordering::Relaxed);
        }
        if wrote == Wrote::Focus {
            if let Some((at, _)) = self.piece().as_mut().filter(|(at, _)| *at == before) {
                *at = *generation;
            }
        }
        action()
    }

    /// Like [`Self::write_as`], updating [`DraftState`] only after a `Wrote::Typed` write succeeds (still holding `writer`).
    fn write_as_draft(
        &self,
        wrote: Wrote,
        bytes: &[u8],
        action: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        self.write_draft_locked(self.write_generation(), wrote, bytes, action)
    }

    fn write_draft_locked(
        &self,
        mut generation: MutexGuard<'_, u64>,
        wrote: Wrote,
        bytes: &[u8],
        action: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        let before = *generation;
        *generation = generation.wrapping_add(1);
        let gen = *generation;
        if wrote == Wrote::Typed {
            self.typed.store(gen, Ordering::Relaxed);
        }
        if wrote == Wrote::Focus {
            if let Some((at, _)) = self.piece().as_mut().filter(|(at, _)| *at == before) {
                *at = gen;
            }
        }
        let result = action();
        if result.is_ok() && wrote == Wrote::Typed {
            self.draft().record(gen, bytes);
        }
        result
    }

    fn piece(&self) -> MutexGuard<'_, Option<(u64, String)>> {
        self.piece
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn write_if_unchanged<R>(
        &self,
        expected: u64,
        bytes: &[u8],
        ready: impl FnOnce() -> bool,
        action: impl FnOnce() -> io::Result<R>,
    ) -> Option<(u64, io::Result<R>)> {
        let generation = self.try_writer()?;
        if *generation != expected || !ready() {
            return None;
        }
        Some(self.write_next(generation, bytes, false, action))
    }

    /// [`Self::write_if_unchanged`] for a caller that minds only what was typed: `expected` is the last write that was.
    fn write_if_untyped<R>(
        &self,
        expected: u64,
        bytes: &[u8],
        ready: impl FnOnce() -> bool,
        action: impl FnOnce() -> io::Result<R>,
    ) -> Option<(u64, io::Result<R>)> {
        let generation = self.try_writer()?;
        if self.typed.load(Ordering::Relaxed) != expected || !ready() {
            return None;
        }
        Some(self.write_next(generation, bytes, false, action))
    }

    /// A write that fails may have changed what the terminal received, so the attempt is counted before it.
    /// Draft state is updated while `generation` is still held, so no concurrent key can slip in between.
    fn write_next<R>(
        &self,
        mut generation: MutexGuard<'_, u64>,
        bytes: &[u8],
        is_node_write: bool,
        action: impl FnOnce() -> io::Result<R>,
    ) -> (u64, io::Result<R>) {
        *generation = generation.wrapping_add(1);
        let gen = *generation;
        self.typed.store(gen, Ordering::Relaxed);
        let result = action();
        if result.is_ok() {
            let mut draft = self.draft();
            if is_node_write {
                draft.last_node_write = gen;
            }
            draft.record_enter_ok(bytes);
        }
        (gen, result)
    }

    /// t-18075: shared implementation of [`InputHandle::write_typed_checked`].
    fn write_typed_checked_line(
        &self,
        bytes: &[u8],
        seen: Option<DraftSnap>,
        start: Option<&PromptStart>,
        action: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<Option<(u64, u64)>> {
        let writer = self.write_generation();
        if let Some(snap) = seen {
            if snap.blocked_by(&self.draft()) {
                if let Some(s) = start {
                    s.mark_draft();
                }
                return Ok(None);
            }
        }
        if let Some(s) = start {
            if !s.try_begin() {
                return Ok(None);
            }
        }
        let before = self.typed.load(Ordering::Relaxed);
        let (after, wrote) = self.write_next(writer, bytes, true, action);
        wrote.map(|()| Some((before, after)))
    }
}

/// t-18075: shared handoff between a prompt job waiting for `writer` and its sender timing out after `ANSWER_WITHIN`.
/// Only one side wins: `try_begin` (job, under `writer`, after the draft check) or `try_give_up` (sender, when `cancel()` is false).
#[derive(Default)]
pub(crate) struct PromptStart(std::sync::atomic::AtomicU8);

const START_WAITING: u8 = 0;
const START_BEGUN: u8 = 1;
const START_GIVEN_UP: u8 = 2;
const START_DRAFT: u8 = 3;

impl PromptStart {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Job calls under `writer` after the draft check passes, right before writing bytes.
    pub(crate) fn try_begin(&self) -> bool {
        self.0
            .compare_exchange(
                START_WAITING,
                START_BEGUN,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    /// Job calls under `writer` if the draft check refuses the write.
    pub(crate) fn mark_draft(&self) {
        let _ = self.0.compare_exchange(
            START_WAITING,
            START_DRAFT,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }

    /// Sender calls after `waiting.cancel()` returns false. Returns `true` if the job was stopped before writing any byte.
    pub(crate) fn try_give_up(&self) -> bool {
        self.0
            .compare_exchange(
                START_WAITING,
                START_GIVEN_UP,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    pub(crate) fn is_draft(&self) -> bool {
        self.0.load(Ordering::Acquire) == START_DRAFT
    }
}

/// t-18075: snapshot of [`DraftState`] taken at the look under the supervisor lock and re-checked under `InputLine::writer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DraftSnap {
    /// Generation of the last unsent draft write, if any.
    pub(crate) at: Option<u64>,
    /// Generation of the last node `write_typed`, used when `prompts_typing > 0` (`A + x + B`).
    pub(crate) node_write: u64,
    /// Whether another prompt was already being typed when the look ran.
    pub(crate) typing: bool,
}

impl DraftSnap {
    fn blocked_by(self, cur: &DraftState) -> bool {
        let Some(at) = cur.at else {
            return false;
        };
        if self.typing {
            at > self.node_write
        } else {
            Some(at) != self.at
        }
    }
}

/// t-18075: tracks whether somebody typed or pasted without submitting Enter since the last Enter succeeded.
/// Bracketed paste (`ESC [ 200 ~` .. `ESC [ 201 ~`) and `ESC` before `\r` are tracked across packet cuts.
#[derive(Debug, Default)]
struct DraftState {
    at: Option<u64>,
    /// t-18749: a task's text of the node stands in the box with what someone typed behind it, and no Enter went out: until the next one.
    held_back: bool,
    /// The last write by someone that held an Enter.
    entered: u64,
    in_paste: bool,
    esc_pending: bool,
    marker: [u8; 6],
    marker_len: usize,
    last_node_write: u64,
}

const PASTE_START: &[u8; 6] = b"\x1b[200~";
const PASTE_END: &[u8; 6] = b"\x1b[201~";

impl DraftState {
    fn record(&mut self, gen: u64, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut saw_draft = false;
        let mut saw_submit = false;
        for &b in bytes {
            let prev_esc = self.esc_pending;
            self.esc_pending = b == 0x1b;
            // Track bracketed paste start/end markers across arbitrary packet boundaries.
            if self.marker_len < self.marker.len() {
                if b == PASTE_START[self.marker_len] || b == PASTE_END[self.marker_len] {
                    self.marker[self.marker_len] = b;
                    self.marker_len += 1;
                    if self.marker_len == 6 {
                        if &self.marker == PASTE_START {
                            self.in_paste = true;
                        } else if &self.marker == PASTE_END {
                            self.in_paste = false;
                        }
                        self.marker_len = 0;
                    }
                    saw_draft = true;
                    continue;
                }
                self.marker_len = 0;
            }
            if b == 0x1b {
                self.marker[0] = 0x1b;
                self.marker_len = 1;
                saw_draft = true;
                continue;
            }
            if self.in_paste {
                saw_draft = true;
                continue;
            }
            // A plain `\r` outside a paste and not preceded by `ESC` (Shift+Enter) submits.
            if b == b'\r' && !prev_esc {
                saw_submit = true;
                saw_draft = false;
            } else {
                saw_draft = true;
            }
        }
        if saw_submit {
            self.held_back = false;
            self.entered = gen;
        }
        if saw_submit && !saw_draft {
            self.at = None;
        } else if saw_draft {
            self.at = Some(gen);
        }
    }

    fn record_enter_ok(&mut self, bytes: &[u8]) {
        if !self.in_paste && bytes.ends_with(b"\r") && !bytes.ends_with(b"\x1b\r") {
            self.at = None;
            self.held_back = false;
        }
    }
}

/// What a write to a program was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrote {
    /// Typed or pasted, by a person or the node.
    Typed,
    /// What a window's terminal sends by itself: a mouse report, an answer to the program's query.
    Report,
    /// A focus report alone: it moves nothing in the program's box, so a kept piece is still the last thing typed.
    Focus,
}

impl Wrote {
    fn of(bytes: &[u8]) -> Self {
        if matches!(bytes, b"\x1b[I" | b"\x1b[O") {
            Self::Focus
        } else if crate::hook_ask::typed_by_person(bytes) {
            Self::Typed
        } else {
            Self::Report
        }
    }
}

/// The most writes an input line holds not yet done ([`InputLine`]); the `limit` of `agent.queue_full` for a line that is full.
pub const LINE_JOBS: usize = 16;
/// The most bytes of writes an input line holds not yet done ([`InputLine`]).
pub const LINE_BYTES: usize = 256 * 1024;

/// Why [`InputHandle::then`] queued nothing.
#[derive(Debug)]
pub enum LineError {
    /// The line already holds [`LINE_JOBS`] writes or [`LINE_BYTES`] not yet done.
    Full,
    /// No thread could be started for it.
    NoThread(io::Error),
}

#[derive(Default)]
struct LineState {
    running: bool,
    /// Writes not yet done: the queued ones and the one being written.
    held: usize,
    /// Their bytes.
    bytes: usize,
    jobs: std::collections::VecDeque<QueuedWrite>,
}

type LineJob = Box<dyn FnOnce() + Send>;

struct QueuedWrite {
    bytes: usize,
    job: LineJob,
    tag: Option<Arc<()>>,
}

pub(crate) struct PendingInput {
    line: Arc<InputLine>,
    tag: Arc<()>,
}

impl PendingInput {
    /// Cancel only if the write is still queued. A running write owns its result.
    pub(crate) fn cancel(self) -> bool {
        self.line.cancel(&self.tag)
    }
}

impl InputLine {
    fn state(&self) -> MutexGuard<'_, LineState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Queues `job` of `bytes`; starts the line's thread when none runs. `Err` (with nothing queued) when the line is full or that
    /// thread cannot be started.
    fn push(self: &Arc<Self>, bytes: usize, job: LineJob) -> Result<(), LineError> {
        self.enqueue(QueuedWrite {
            bytes,
            job,
            tag: None,
        })
    }

    fn enqueue(self: &Arc<Self>, entry: QueuedWrite) -> Result<(), LineError> {
        let mut st = self.state();
        if st.held >= LINE_JOBS
            || (st.held > 0 && st.bytes.saturating_add(entry.bytes) > LINE_BYTES)
        {
            return Err(LineError::Full);
        }
        st.held += 1;
        st.bytes = st.bytes.saturating_add(entry.bytes);
        st.jobs.push_back(entry);
        if st.running {
            return Ok(());
        }
        // Started with the lock held: the line was idle, so the queue holds only this job, and the new thread waits for the lock.
        let line = Arc::clone(self);
        match std::thread::Builder::new()
            .name("agora-input-line".into())
            .spawn(move || line.drain())
        {
            Ok(_) => {
                st.running = true;
                Ok(())
            }
            Err(e) => {
                let failed = std::mem::take(&mut *st);
                drop(st);
                drop(failed);
                Err(LineError::NoThread(e))
            }
        }
    }

    fn cancel(&self, tag: &Arc<()>) -> bool {
        let mut st = self.state();
        let removed = st
            .jobs
            .iter()
            .position(|entry| entry.tag.as_ref().is_some_and(|id| Arc::ptr_eq(id, tag)))
            .and_then(|index| st.jobs.remove(index));
        let Some(entry) = removed else {
            return false;
        };
        st.held -= 1;
        st.bytes -= entry.bytes;
        // A dropped job can take the supervisor lock to release its typing reservation.
        drop(st);
        drop(entry);
        true
    }

    fn drain(&self) {
        // The bytes of the write just done, given back with the next look at the queue.
        let mut finished: Option<usize> = None;
        loop {
            let QueuedWrite { bytes, job, .. } = {
                let mut st = self.state();
                if let Some(b) = finished.take() {
                    st.held = st.held.saturating_sub(1);
                    st.bytes = st.bytes.saturating_sub(b);
                }
                match st.jobs.pop_front() {
                    Some(next) => next,
                    None => {
                        st.running = false;
                        return;
                    }
                }
            };
            // A job that panicked must not leave the line marked running with nobody draining it.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            finished = Some(bytes);
        }
    }
}

impl InputHandle {
    #[cfg(test)]
    pub(crate) fn with_test_ops(mut self, ops: Arc<dyn TestInputOps>) -> Self {
        self.test_ops = Some(ops);
        self
    }

    /// Read-only exit check for held terminals (`None` for direct terminals, `Some(true)` only when
    /// the holder confirms exit, `Some(false)` while running, detached, timed out, or unreachable).
    pub fn held_child_exited(&self) -> Option<bool> {
        #[cfg(test)]
        if let Some(ops) = &self.test_ops {
            return ops.held_child_exited();
        }
        self.control.held_child_exited()
    }

    #[cfg(test)]
    pub(crate) fn hold_writer_for_test(&self, action: impl FnOnce()) {
        self.line.write(action);
    }

    #[cfg(test)]
    pub(crate) fn has_claimed_job_for_test(&self) -> bool {
        let state = self.line.state();
        state.held > state.jobs.len()
    }

    /// Send input to the process (see [`PtyControl::write_input`]), counted once it was written.
    pub fn write_input(&self, bytes: &[u8]) -> io::Result<()> {
        let wrote = Wrote::of(bytes);
        self.line
            .write_as_draft(wrote, bytes, || self.write_counted(bytes))
    }

    /// Check Stop only after acquiring the writer, before counting or writing any input. Gives the paste's number, for
    /// [`Self::write_behind`]; `None`: Stop was first, and nothing was written.
    pub(crate) fn write_paste_if(
        &self,
        bytes: &[u8],
        start: impl FnOnce() -> bool,
    ) -> io::Result<Option<u64>> {
        let wrote = Wrote::of(bytes);
        let writer = self.line.write_generation();
        if !start() {
            return Ok(None);
        }
        let paste = writer.wrapping_add(1);
        self.line
            .write_draft_locked(writer, wrote, bytes, || self.write_counted(bytes))?;
        Ok(Some(paste))
    }

    /// t-18749: the Enter of a task's text, pasted as the write `paste`, when nobody typed since. `true` also when the person pressed
    /// Enter there meanwhile: the text went with it, and none is added. `false`: somebody typed, and the box holds the text with their letters, and is marked so in the same hold of the writer ([`TerminalHandle::held_back`]).
    pub(crate) fn enter_behind_paste(&self, paste: u64) -> io::Result<bool> {
        let writer = self.line.write_generation();
        if self.line.typed.load(Ordering::Relaxed) != paste {
            let mut draft = self.line.draft();
            let entered = draft.entered > paste;
            draft.held_back = !entered;
            return Ok(entered);
        }
        let (_, wrote) = self
            .line
            .write_next(writer, b"\r", false, || self.write_counted(b"\r"));
        wrote.map(|()| true)
    }

    /// t-18075: types `bytes` for the node, refusing with `Ok(None)` (nothing written) if a later draft key arrived after `seen`
    /// or if the sender already gave up via `start`.
    pub(crate) fn write_typed_checked(
        &self,
        bytes: &[u8],
        seen: Option<DraftSnap>,
        start: Option<&PromptStart>,
    ) -> io::Result<Option<(u64, u64)>> {
        self.line
            .write_typed_checked_line(bytes, seen, start, || self.write_counted(bytes))
    }

    /// Types `bytes` when nobody typed since the write `typed`, waiting its turn behind a write under way. `None`: somebody did.
    pub(crate) fn write_behind(&self, typed: u64, bytes: &[u8]) -> io::Result<Option<u64>> {
        let writer = self.line.write_generation();
        if self.line.typed.load(Ordering::Relaxed) != typed {
            return Ok(None);
        }
        let (after, wrote) = self
            .line
            .write_next(writer, bytes, false, || self.write_counted(bytes));
        wrote.map(|()| Some(after))
    }

    /// Remembers `piece`, written by the node as write `generation`: the beginning of a text whose rest may never follow. Any later
    /// write to the terminal but a focus report makes it nobody's ([`Self::own_piece`]).
    pub(crate) fn keep_piece(&self, generation: u64, piece: String) {
        *self.line.piece() = Some((generation, piece));
    }

    /// The piece is taken for lost: the program did not show it for as long as it was waited for.
    pub(crate) fn forget_piece(&self) {
        *self.line.piece() = None;
    }

    /// The piece of a text the node typed on its own, if nothing was written to the terminal since.
    pub(crate) fn own_piece(&self) -> Option<String> {
        let generation = self.try_write_generation()?;
        let piece = self.line.piece();
        let (at, piece) = piece.as_ref()?;
        (*at == generation).then(|| piece.clone())
    }

    /// Marks the last write attempt before a look at the live composer, if the writer is available.
    pub(crate) fn try_write_generation(&self) -> Option<u64> {
        Some(*self.line.try_writer()?)
    }

    /// The last write that was typed, if the writer is available: what [`Self::write_if_untyped`] takes.
    pub(crate) fn try_typed_generation(&self) -> Option<u64> {
        let _writer = self.line.try_writer()?;
        Some(self.line.typed.load(Ordering::Relaxed))
    }

    /// [`Self::write_if_unchanged`], where a report of the window's terminal since `typed` is no change. `ready` runs with the writer
    /// held, so it must not wait for a lock: a person's key would wait with it.
    pub(crate) fn write_if_untyped(
        &self,
        typed: u64,
        bytes: &[u8],
        ready: impl FnOnce() -> bool,
    ) -> io::Result<Option<u64>> {
        match self
            .line
            .write_if_untyped(typed, bytes, ready, || self.write_counted(bytes))
        {
            Some((next, result)) => result.map(|()| Some(next)),
            None => Ok(None),
        }
    }

    /// Try to send without waiting behind another writer. Run the final readiness check after acquiring the writer and
    /// matching `generation`, before attempting any bytes. The returned generation can guard a following write.
    pub(crate) fn write_if_unchanged(
        &self,
        generation: u64,
        bytes: &[u8],
        ready: impl FnOnce() -> bool,
    ) -> io::Result<Option<u64>> {
        match self
            .line
            .write_if_unchanged(generation, bytes, ready, || self.write_counted(bytes))
        {
            Some((next, result)) => result.map(|()| Some(next)),
            None => Ok(None),
        }
    }

    fn write_counted(&self, bytes: &[u8]) -> io::Result<()> {
        #[cfg(test)]
        if let Some(ops) = &self.test_ops {
            ops.write_input(bytes)?;
            self.inputs.note();
            return Ok(());
        }
        self.control.write_input(bytes)?;
        self.inputs.note();
        Ok(())
    }

    /// Runs `job`, a write of about `bytes`, with this handle on the terminal's input line ([`InputLine`]): after every write queued
    /// before it, on a thread of its own, so the caller never waits for the program to read. `Err` (nothing queued) when the line is
    /// full or no thread could be started.
    pub fn then(
        &self,
        bytes: usize,
        job: impl FnOnce(&InputHandle) + Send + 'static,
    ) -> Result<(), LineError> {
        let handle = self.clone();
        self.line.push(bytes, Box::new(move || job(&handle)))
    }

    /// Like [`Self::then`], with a handle to remove the work before the input line starts it.
    pub(crate) fn then_cancellable(
        &self,
        bytes: usize,
        job: impl FnOnce(&InputHandle) + Send + 'static,
    ) -> Result<PendingInput, LineError> {
        let handle = self.clone();
        let tag = Arc::new(());
        self.line.enqueue(QueuedWrite {
            bytes,
            job: Box::new(move || job(&handle)),
            tag: Some(Arc::clone(&tag)),
        })?;
        Ok(PendingInput {
            line: Arc::clone(&self.line),
            tag,
        })
    }

    /// Resize the process's terminal (see [`PtyControl::resize`]); not input.
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.control.resize(cols, rows)
    }
}

impl TerminalHandle {
    /// Take ownership of a running PTY and start its actor.
    pub fn start(pty: Box<dyn Pty>, options: TerminalOptions) -> io::Result<Self> {
        Self::start_with_output(pty, options, &[])
    }

    /// [`Self::start`] for a terminal the node takes over (ADR-0079 decision 4): `earlier` is what the terminal showed since the node
    /// last read it (the holder's buffer), fed to the screen before anything live.
    pub fn start_with_output(
        pty: Box<dyn Pty>,
        options: TerminalOptions,
        earlier: &[u8],
    ) -> io::Result<Self> {
        let term = AlacrittyTerminal::with_scrollback(options.size, options.scrollback);
        Self::start_term(pty, term, earlier, false)
    }

    pub(crate) fn start_held(
        pty: Box<dyn Pty>,
        options: TerminalOptions,
        earlier: &[u8],
        snapshot: Option<Vec<u8>>,
        record: bool,
        kept: Option<crate::terminal_modes::Kept>,
    ) -> io::Result<Self> {
        // t-12031: no snapshot (the node before ended unclean): the modes the program set at its start, which it never says again,
        // come first, then what the holder buffered.
        let earlier: std::borrow::Cow<[u8]> = match kept.filter(|_| snapshot.is_none()) {
            Some(k) => [k.preamble().as_bytes(), earlier].concat().into(),
            None => earlier.into(),
        };
        let term = snapshot
            .and_then(|data| AlacrittyTerminal::from_handoff(data, options.scrollback))
            .unwrap_or_else(|| {
                if record {
                    AlacrittyTerminal::new_held(options.size, options.scrollback)
                } else {
                    AlacrittyTerminal::with_scrollback(options.size, options.scrollback)
                }
            });
        Self::start_term(pty, term, &earlier, true).map(Self::into_held)
    }

    fn start_term(
        pty: Box<dyn Pty>,
        mut term: AlacrittyTerminal,
        earlier: &[u8],
        held: bool,
    ) -> io::Result<Self> {
        let pid = pty.pid();
        let control = pty.control()?;
        if !earlier.is_empty() {
            term.feed(earlier);
        }
        let inner = Arc::new(Inner {
            draining: AtomicBool::new(false),
            drained: AtomicBool::new(false),
            let_go: Arc::default(),
            shared: Mutex::new(Shared {
                term: Box::new(term),
                seq: 0,
                exit: None,
                subscribers: Vec::new(),
                waiters: 0,
            }),
            changed: Condvar::new(),
            exit_wake: std::sync::OnceLock::new(),
        });
        let actor_inner = Arc::clone(&inner);
        let thread = std::thread::Builder::new()
            .name("agora-terminal".into())
            .spawn(move || run(pty, &actor_inner, held))?;
        Ok(Self {
            inner,
            control: Some(control),
            pid,
            launch: LAUNCHES.fetch_add(1, Ordering::Relaxed),
            started: None,
            thread: Some(thread),
            held: false,
            launch_file: None,
            held_confined: None,
            kept: None,
            unconfined_kept: None,
            scoped_at: None,
            inputs: Arc::default(),
            line: Arc::default(),
            report_token: None,
            open_only: None,
            host_protocol: None,
            taken_up: false,
            native_session_hooks: None,
            listed: None,
        })
    }

    /// #933: keeps this launch's generated Git file for as long as the handle, so it is removed when the process ends or is stopped.
    #[must_use]
    pub(crate) fn with_launch_file(mut self, file: Option<crate::gitconfig::LaunchFile>) -> Self {
        self.launch_file = file;
        self
    }

    /// t-6584 step 5: marks this held process as one the holder started confined, as checked (`namespaced`: its own namespaces were
    /// planned and found), so the session ledger records it for the node that takes it up next.
    #[must_use]
    pub(crate) fn confined_in_holder(mut self, namespaced: bool) -> Self {
        self.held_confined = Some(namespaced);
        self
    }

    /// t-11636 slice 4b: marks this held process as a kept start ([`crate::supervisor`]'s kept start checked it), recorded with its
    /// kept job's name for the node that takes it up next.
    pub(crate) fn kept_by(mut self, kept: crate::kept::KeptAgent) -> Self {
        self.held_confined = Some(false);
        self.kept = Some(Box::new(kept));
        self
    }

    /// t-11636 slice 5c: this taken-up kept agent did not check out: it counts as unconfined, its job's name kept for the session
    /// ledger only ([`Self::unconfined_kept_job`]). Nothing about how it is confined changes: `held_confined` and `kept` stay `None`.
    pub(crate) fn in_unconfined_kept_job(mut self, job: crate::kept::KeptJobName) -> Self {
        self.unconfined_kept = Some(job);
        self
    }

    /// t-11636 slice 5c: the kept job's name of a kept agent that counts as unconfined, for the session ledger's sweep only.
    pub(crate) fn unconfined_kept_job(&self) -> Option<&crate::kept::KeptJobName> {
        self.unconfined_kept.as_ref()
    }

    /// t-11636 slice 4b: the kept job's name of a kept start, for the session ledger. `None`: not a kept start.
    pub(crate) fn kept_job(&self) -> Option<&crate::kept::KeptJobName> {
        self.kept.as_deref().map(crate::kept::KeptAgent::job)
    }

    /// t-6584 step 5: how the holder confined this process (`Some((namespaced, its Git file))`), or `None` when it did not.
    pub(crate) fn held_confinement(&self) -> Option<(bool, Option<&std::path::Path>)> {
        self.held_confined.map(|ns| {
            (
                ns,
                self.launch_file
                    .as_ref()
                    .map(crate::gitconfig::LaunchFile::path),
            )
        })
    }

    /// ADR-0118: the report token this process was started with (a replacement process gets a new handle and a new token).
    #[must_use]
    pub(crate) fn with_run_tokens(
        mut self,
        token: Option<String>,
        open_only: Option<String>,
    ) -> Self {
        self.open_only = open_only;
        self.report_token = token;
        self
    }

    /// ADR-0190: records that this process was started in host mode speaking `protocol`.
    #[must_use]
    pub(crate) fn with_host_protocol(mut self, protocol: Option<u32>) -> Self {
        self.host_protocol = protocol;
        self
    }

    /// ADR-0190 decision 3 (slice 4): marks this process as taken up from the holder after a node restart ([`Self::taken_up`]).
    #[must_use]
    pub(crate) fn into_taken_up(mut self) -> Self {
        self.taken_up = true;
        self
    }

    /// ADR-0190 decision 3 (slice 4): this process was taken up from the holder after a node restart: it is known to be in
    /// host mode only when its [`Self::host_protocol`] says so (ADR-0190 Amendment D). A process this node launched, restarts included, is
    /// not taken up.
    pub fn taken_up(&self) -> bool {
        self.taken_up
    }

    /// ADR-0190: the host protocol version this process speaks, as its launch here decided; `None` for a process started as the screen
    /// kinds are. One taken up from the holder after a node restart keeps it when the ledger recorded it for that process and
    /// the holder kept its token (Amendment D); otherwise it is `None` here even when it was started in host mode.
    pub fn host_protocol(&self) -> Option<u32> {
        self.host_protocol
    }

    /// ADR-0118: the token this process may report its state with; `None` when it was given none (no hooks, policy off, or a process
    /// taken up from the holder, which reports through the screen until its next launch).
    pub fn report_token(&self) -> Option<&str> {
        self.report_token.as_deref()
    }

    pub(crate) fn open_url_token(&self) -> Option<&str> {
        self.open_only.as_deref()
    }

    #[must_use]
    pub(crate) fn with_native_session_hooks(mut self, commands: Option<Vec<String>>) -> Self {
        self.native_session_hooks =
            commands.map(|commands| Box::new(NativeSessionHooks { commands }));
        self
    }

    pub(crate) fn native_session_hooks(&self) -> Option<&[String]> {
        self.native_session_hooks
            .as_ref()
            .map(|hooks| hooks.commands.as_slice())
    }

    /// Marks this process as started in a scope of its own, now (see [`Self::scoped_at`]).
    #[must_use]
    pub(crate) fn scoped(mut self, scoped: bool) -> Self {
        self.scoped_at = scoped.then(Instant::now);
        self
    }

    /// When this process was started through `systemd-run` in a scope of its own; `None` when it was not.
    pub(crate) fn scoped_at(&self) -> Option<Instant> {
        self.scoped_at
    }

    /// Marks this terminal's process as the holder's (see [`Self::is_held`]).
    #[must_use]
    pub fn into_held(mut self) -> Self {
        self.held = true;
        self
    }

    /// ADR-0079: the process belongs to the terminal holder and outlives the node.
    pub fn is_held(&self) -> bool {
        self.held
    }

    /// ADR-0079: the node is stopping and leaves a held agent running: reading its terminal ends, and dropping this handle no longer
    /// ends it. A terminal the node owns outright is unaffected (dropping it kills the agent, as before).
    pub fn detach(&self) {
        if let Some(c) = &self.control {
            // t-12083: first, so what ends its subscriptions from here on is told as the node letting go, not as an exit.
            if self.held {
                self.inner.let_go.store(true, Ordering::Release);
            }
            c.detach();
        }
    }

    /// The modes the program set, as the emulator follows them (t-12031: kept in a file for a node that ends unclean).
    pub(crate) fn kept_modes(&self) -> crate::terminal_modes::Kept {
        crate::terminal_modes::Kept::of(&self.inner.lock().term.modes())
    }

    /// Bytes for the emulator as if the program wrote them (the supervisor's tests of what the tick reads).
    #[cfg(test)]
    pub(crate) fn feed_for_test(&self, bytes: &[u8]) {
        bump(&self.inner, |s| s.term.feed(bytes));
    }

    /// Counts every change of the screen ([`Snapshot::seq`]), without taking one.
    pub(crate) fn seq(&self) -> u64 {
        self.inner.lock().seq
    }

    /// Whether somebody reads the output now (a window, a terminal client, the CLI), and the count of screen changes, under one lock.
    pub(crate) fn watched_and_seq(&self) -> (bool, u64) {
        let g = self.inner.lock();
        let watched = g
            .subscribers
            .iter()
            .any(|s| !s.closed.load(Ordering::Acquire));
        (watched, g.seq)
    }

    /// Whether no row of the live screen shows anything.
    pub(crate) fn blank(&self) -> bool {
        self.inspect(|t| (0..t.size().rows).all(|row| t.line(row).trim().is_empty()))
    }

    pub(crate) fn vt_size(&self) -> Size {
        self.inner.lock().term.size()
    }

    /// Hand off ownership of the reader to the bounded shutdown worker. The actor must observe
    /// queue disconnection, not just the synthetic exit returned by a detached PTY.
    pub(crate) fn handoff_job(
        &mut self,
    ) -> Option<impl FnOnce() -> Option<Vec<u8>> + Send + 'static + use<>> {
        if !self.held {
            return None;
        }
        // Keep the original control for shutdown's detach even if the worker cannot be spawned.
        let control = self.control.as_ref()?.clone();
        let thread = self.thread.take()?;
        let inner = Arc::clone(&self.inner);
        Some(move || {
            inner.let_go.store(true, Ordering::Release);
            inner.draining.store(true, Ordering::Release);
            control.detach_draining();
            thread.join().ok()?;
            if !inner.drained.load(Ordering::Acquire) {
                return None;
            }
            let mut shared = inner.lock();
            let term = shared.term.as_mut();
            term.take_handoff().or_else(|| standing_screen(term))
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Which process this handle runs, as a number no other handle of this node process has (a pid can be used again): what the node
    /// learns about one process of an agent (its session file, #925) is kept under it, so it is never taken for the agent's next one.
    pub fn launch(&self) -> u64 {
        self.launch
    }

    /// A time before this process started (taken before it was spawned, or for one taken up from the holder, a bound the ledger kept):
    /// no file it wrote is older (#925). `None` when the node does not know one.
    pub fn started(&self) -> Option<SystemTime> {
        self.started
    }

    /// Records [`Self::started`].
    #[must_use]
    pub fn started_after(mut self, bound: SystemTime) -> Self {
        self.started = Some(bound);
        self
    }

    fn control(&self) -> io::Result<&PtyControl> {
        self.control
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "terminal stopped"))
    }

    /// ADR-0094: the name of the program in the terminal's foreground (its foreground process group's leader; on Windows, which has no
    /// foreground group for a pseudoconsole, the shell's newest direct child followed down through shells, Amendment A) when that is not
    /// the terminal's own program: what a person started by hand in a plain terminal. `None` while the terminal's own program is in front.
    /// The name only (the system's short name for the process), never its arguments; read-only, and never in the output path.
    pub fn foreground_program(&self) -> io::Result<Option<String>> {
        let front = self.control()?.foreground_pid()?;
        if front == 0 || front == self.pid {
            return Ok(None);
        }
        agora_platform::process_name(front).map(Some)
    }

    /// t-18075: current draft state snapshot (used at the supervisor look before queueing a prompt).
    pub(crate) fn draft_snap(&self, typing: bool) -> DraftSnap {
        let d = self.line.draft();
        DraftSnap {
            at: d.at,
            node_write: d.last_node_write,
            typing,
        }
    }

    /// t-18749: whether a task's text stands in the box with someone's letters behind it, its Enter never pressed, as far as the writes
    /// say: no Enter went out since, and no turn began ([`Self::set_held_back`]).
    pub(crate) fn held_back(&self) -> bool {
        self.line.draft().held_back
    }

    /// Says so after a restart of the node, whose writes before it are not known here; or that a turn began, so the box let it go.
    pub(crate) fn set_held_back(&self, held_back: bool) {
        self.line.draft().held_back = held_back;
    }

    /// A handle that writes input without the terminal (or whatever lock reached it): clone it, let go of the locks, then
    /// write. A program that never reads its input blocks the writer, and only the writer.
    pub fn input_handle(&self) -> io::Result<InputHandle> {
        Ok(InputHandle {
            control: self.control()?.clone(),
            inputs: Arc::clone(&self.inputs),
            line: Arc::clone(&self.line),
            #[cfg(test)]
            test_ops: None,
        })
    }

    /// Send input to the process, immediately and on the caller's thread. Blocks only while the process is
    /// not reading and the terminal's input queue is full.
    pub fn send_input(&self, bytes: Vec<u8>) -> io::Result<()> {
        self.input_handle()?.write_input(&bytes)
    }

    /// ADR-0117: how many writes of input reached the process so far.
    pub fn inputs(&self) -> u64 {
        self.inputs
            .writes
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// ADR-0117: when the last write of input reached the process (`None` before any).
    pub fn last_input(&self) -> Option<Instant> {
        match self
            .inputs
            .last_ms
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            0 => None,
            ms => Some(input_epoch() + std::time::Duration::from_millis(ms - 1)),
        }
    }

    /// Resize the terminal. The PTY and the screen change together, between two output chunks.
    pub fn resize(&self, size: Size) -> io::Result<()> {
        resize_in(&self.inner, self.control()?, size)
    }

    /// t-5867: lists this terminal in `terminals` under `key` until the handle is dropped, so its input and size are reached through the
    /// list ([`Terminals::get`]) without the lock that holds the handle (the supervisor's, which an agent's start or stop holds for
    /// tens of milliseconds). Listing it again under another key moves it.
    pub fn list_in(&mut self, terminals: &Arc<Terminals>, key: TerminalKey) {
        if let Some((old, old_key)) = self.listed.take() {
            old.remove(&old_key, self.launch);
        }
        if let Ok(input) = self.input_handle() {
            terminals.insert(
                key.clone(),
                self.launch,
                TerminalLink {
                    inner: Arc::clone(&self.inner),
                    input,
                },
            );
            self.listed = Some((Arc::clone(terminals), key));
        }
    }
}

/// The size change of [`TerminalHandle::resize`], for the handle and for its listing ([`TerminalLink::resize`]).
fn resize_in(inner: &Inner, control: &PtyControl, size: Size) -> io::Result<()> {
    let mut g = inner.lock();
    // The size the screen will really have (it keeps a minimum width): the process's terminal and the clients get that one, so a
    // request for one column leaves the screen, the process and the broadcast in agreement, not the process at one column.
    let size = g.term.clamp_size(size);
    // The same size again changes nothing; a console that is resized needlessly can drop input typed at that moment (Git `sh`
    // on Windows lost the first key this way).
    if g.term.size() == size {
        return Ok(());
    }
    control.resize(size.cols, size.rows)?;
    g.term.resize(size);
    broadcast(&mut g, &Output::Resize(size));
    inner.advance(g);
    Ok(())
}

/// t-5867: which of a node's terminals a listing is: an agent's, or a terminal sign-in's (both by the agent id the terminal id names).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TerminalKey {
    Agent(String),
    SignIn(String),
}

/// t-5867: what input, a size change and a subscription (t-5903) need of a listed terminal, without its handle: its screen and a way to
/// write to it.
#[derive(Clone)]
pub struct TerminalLink {
    inner: Arc<Inner>,
    input: InputHandle,
}

impl TerminalLink {
    /// The terminal's input, as [`TerminalHandle::input_handle`] gives it.
    pub fn input_handle(&self) -> InputHandle {
        self.input.clone()
    }

    /// [`TerminalHandle::resize`].
    pub fn resize(&self, size: Size) -> io::Result<()> {
        resize_in(&self.inner, &self.input.control, size)
    }

    /// [`TerminalHandle::watch`] (t-5903: a subscription found through the list).
    pub fn watch(&self) -> TerminalWatch {
        TerminalWatch {
            inner: Arc::clone(&self.inner),
        }
    }
}

fn attach_exit_wake(inner: &Inner, wake: &Arc<crate::wake::SuperviseWake>) {
    if inner.exit_wake.set(Arc::clone(wake)).is_ok() {
        let already_ended = inner.lock().exit.is_some();
        if already_ended {
            wake.notify();
        }
    }
}

/// t-5867: the node's live terminals by [`TerminalKey`], under a lock of their own held only to look one up, so a person's keys and size
/// never wait for the supervisor's lock (an agent's start holds it across its worktree and its spawn, a stop across the kill and join:
/// 80–160 ms each, measured by `agora-bench pipeline`). A handle lists itself ([`TerminalHandle::list_in`]) and takes itself out when
/// dropped, before its process is killed: what is listed is exactly what the supervisor holds.
#[derive(Default)]
pub struct Terminals {
    listed: Mutex<std::collections::HashMap<TerminalKey, (u64, TerminalLink)>>,
    /// ADR-0100 Amendment C: what ended agents left on their screens. Never looked at for input or a size.
    ended: ended::EndedTerminals,
    /// t-16620: woken once any listed terminal's process ends (attached on insert, zero work in `Supervisor::tick`).
    exit_wake: std::sync::OnceLock<Arc<crate::wake::SuperviseWake>>,
}

impl Terminals {
    fn map(&self) -> MutexGuard<'_, std::collections::HashMap<TerminalKey, (u64, TerminalLink)>> {
        self.listed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn set_exit_wake(&self, wake: Arc<crate::wake::SuperviseWake>) {
        if self.exit_wake.set(Arc::clone(&wake)).is_ok() {
            let links: Vec<Arc<Inner>> = self
                .map()
                .values()
                .map(|(_, link)| Arc::clone(&link.inner))
                .collect();
            for inner in links {
                attach_exit_wake(&inner, &wake);
            }
        }
    }

    fn insert(&self, key: TerminalKey, launch: u64, link: TerminalLink) {
        // ADR-0100 Amendment C: an agent that runs again has a screen of its own; the ended run's goes.
        if let TerminalKey::Agent(id) = &key {
            self.ended.remove(id);
        }
        let inner = Arc::clone(&link.inner);
        self.map().insert(key, (launch, link));
        if let Some(wake) = self.exit_wake.get() {
            attach_exit_wake(&inner, wake);
        }
    }

    /// Takes out `key` if it still lists the process `launch`: a restart lists its new process before the old handle is dropped.
    fn remove(&self, key: &TerminalKey, launch: u64) {
        let mut map = self.map();
        if map.get(key).is_some_and(|(l, _)| *l == launch) {
            map.remove(key);
        }
    }

    /// The terminal listed under `key`; `None` when the node holds none there.
    pub fn get(&self, key: &TerminalKey) -> Option<TerminalLink> {
        self.map().get(key).map(|(_, link)| link.clone())
    }
}

impl TerminalHandle {
    /// Kill the process and its group.
    pub fn kill(&self) -> io::Result<()> {
        self.control()?.kill()
    }

    /// Run `f` against the live terminal (for screen detection) without copying it. Keep `f` short: it holds
    /// the lock the actor needs to feed output.
    pub fn inspect<R>(&self, f: impl FnOnce(&dyn Terminal) -> R) -> R {
        f(self.inner.lock().term.as_ref())
    }

    /// Subscribe to live output. Returns the current screen and a subscription that delivers everything
    /// the process writes after exactly that screen: registration and snapshot happen under one lock, so
    /// there is no gap and no duplicate. A client renders the snapshot, then applies the items in order. A subscriber of a terminal
    /// whose program already ended finds [`Output::Exited`] waiting first (F1481).
    pub fn subscribe(&self) -> (Snapshot, OutputSubscription) {
        let (_, snapshot, sub) = self.subscribe_with_history(0);
        (snapshot, sub)
    }

    /// [`Self::subscribe`] for a window that asks for `lines` lines of history (ADR-0100 decision 2); see
    /// [`TerminalWatch::subscribe_with_history`].
    pub fn subscribe_with_history(
        &self,
        lines: usize,
    ) -> (Vec<Vec<u8>>, Snapshot, OutputSubscription) {
        self.watch().subscribe_with_history(lines)
    }

    /// A handle to subscribe with after letting go of whatever lock reached this terminal (the supervisor's), so copying and
    /// formatting a history (ADR-0100) never holds up other commands, input among them. It does not keep the process running.
    pub fn watch(&self) -> TerminalWatch {
        TerminalWatch {
            inner: Arc::clone(&self.inner),
        }
    }

    /// After [`Output::Lagged`]: discard what is queued, clear the lag, and return a fresh snapshot that
    /// the following items continue from. Never with history (ADR-0100 decision 2): a window that wants it subscribes again.
    pub fn resync(&self, sub: &OutputSubscription) -> Snapshot {
        resync_in(&self.inner, sub)
    }

    /// How the process ended, once it has. Cheap: no screen is copied (the supervisor polls this).
    pub fn exit_status(&self) -> Option<ExitStatus> {
        self.inner.lock().exit
    }

    pub fn snapshot(&self) -> Snapshot {
        snapshot_of(&self.inner.lock())
    }

    /// Whether the program turned on bracketed paste (DECSET 2004), read without copying the screen.
    pub fn bracketed_paste(&self) -> bool {
        self.inner.lock().term.modes().bracketed_paste
    }

    /// Block until the snapshot sequence is greater than `after` or the timeout passes; returns the
    /// current snapshot either way.
    pub fn wait_change(&self, after: u64, timeout: Duration) -> Snapshot {
        let deadline = Instant::now().checked_add(timeout);
        let mut guard = self.inner.lock();
        if guard.seq <= after {
            guard.waiters += 1;
            while guard.seq <= after {
                let left = match deadline {
                    Some(d) => d.saturating_duration_since(Instant::now()),
                    None => Duration::MAX,
                };
                if left.is_zero() {
                    break;
                }
                guard = self
                    .inner
                    .changed
                    .wait_timeout(guard, left)
                    .map(|(g, _)| g)
                    .unwrap_or_else(|e| e.into_inner().0);
            }
            guard.waiters -= 1;
        }
        snapshot_of(&guard)
    }
}

/// A terminal to subscribe to, held without its [`TerminalHandle`] (see [`TerminalHandle::watch`]).
pub struct TerminalWatch {
    inner: Arc<Inner>,
}

impl TerminalWatch {
    /// [`TerminalHandle::subscribe`] that also returns the kind 4 frames putting the newest `lines` scrollback lines into the
    /// window's own scrollback (ADR-0100 decision 2), sent before the snapshot: none for 0, while the program is on the alternate
    /// screen, or when nothing is kept. History, screen and registration are captured under one lock, so the history ends where the
    /// snapshot begins; the cells are copied under it (bounded by the byte cap) and formatted after it is released. When the program
    /// already ended, [`Output::Exited`] is queued on the new subscription first (F1481).
    pub fn subscribe_with_history(
        &self,
        lines: usize,
    ) -> (Vec<Vec<u8>>, Snapshot, OutputSubscription) {
        let (tx, rx) = sync_channel(SUBSCRIBER_QUEUE);
        let closed = Arc::new(AtomicBool::new(false));
        let lagged = Arc::new(AtomicBool::new(false));
        let (history, repaint) = {
            let mut g = self.inner.lock();
            let history = (lines > 0).then(|| HistoryCapture::capture(g.term.as_ref(), lines));
            let (seq, exit) = (g.seq, g.exit);
            let repaint = Repaint::capture(g.term.as_mut(), seq, exit);
            // F1481: the process already ended, so its `Exited` went out before this subscriber was there. It gets it first (an
            // empty queue has room), and the window hears the code rather than an unknown end once the terminal is let go.
            if let Some(st) = g.exit {
                let _ = tx.try_send(Output::Exited(st));
            }
            g.subscribers.push(Subscriber {
                tx,
                lagged: Arc::clone(&lagged),
                closed: Arc::clone(&closed),
            });
            (history, repaint)
        };
        let frames = history.map(HistoryCapture::into_frames).unwrap_or_default();
        (
            frames,
            repaint.into_snapshot(),
            OutputSubscription {
                rx,
                lagged,
                terminal: Arc::downgrade(&self.inner),
                pending: Arc::new(AtomicBool::new(false)),
                closed,
                let_go: Arc::clone(&self.inner.let_go),
            },
        )
    }
}

impl Drop for TerminalHandle {
    fn drop(&mut self) {
        // t-5867: out of the list first, so a key that comes now is told the terminal is gone, as it would be without the list, and
        // the list's copy of the PTY is not one more holding the child up below.
        if let Some((terminals, key)) = self.listed.take() {
            terminals.remove(&key, self.launch);
        }
        // Kill first, then release our copy of the PTY before waiting for the actor: a child blocked
        // writing into a full terminal can only finish dying once every copy of the master is closed.
        if let Some(c) = self.control.take() {
            let _ = c.kill();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn resync_in(inner: &Inner, sub: &OutputSubscription) -> Snapshot {
    let repaint = {
        let mut g = inner.lock();
        while sub.rx.try_recv().is_ok() {}
        sub.lagged.store(false, Ordering::Release);
        // A screen asked for went with the rest: the fresh one stands for it.
        sub.pending.store(false, Ordering::Release);
        let (seq, exit) = (g.seq, g.exit);
        Repaint::capture(g.term.as_mut(), seq, exit)
    };
    repaint.into_snapshot()
}

fn bump(inner: &Inner, f: impl FnOnce(&mut Shared)) {
    let mut g = inner.lock();
    f(&mut g);
    inner.advance(g);
}

/// While the program is quiet: what the emulator held back until a time passed is applied, and only then is it a change (G003). A
/// frame drawn inside a synchronized update the program never ended, and followed by nothing (a program waiting for a key), so
/// reaches the screen detection and a repaint read, and wakes those waiting for a change, within one [`IDLE_CHECK`]. The window's own
/// emulator already got the bytes and keeps its own timeout, so nothing is sent.
fn settle_quiet(inner: &Inner) {
    let mut g = inner.lock();
    if g.term.settle() {
        inner.advance(g);
    }
}

/// How often the actor checks that the child still exists, idle or not (F1480). Normally the output channel closing ends the
/// loop at once; this only matters when a descendant that escaped the process group keeps the PTY open.
const IDLE_CHECK: Duration = Duration::from_secs(1);

// After a full quiet second, wake held terminals on a common second boundary
// so concurrent exit checks can share one holder List. Only shorten a wait.
// Output resets the quiet period.
fn next_idle_check(elapsed: Duration) -> Duration {
    IDLE_CHECK - Duration::from_nanos((elapsed.as_nanos() % IDLE_CHECK.as_nanos()) as u64)
}

fn run(mut pty: Box<dyn Pty>, inner: &Inner, held: bool) {
    // F1480: a descendant outside the process group that keeps the terminal open and writes more often than `IDLE_CHECK` never lets
    // the channel go quiet, so the child is also looked for at that pace while output flows (one clock read per chunk). Once it is
    // gone, what it printed last still has one more `IDLE_CHECK` to reach the screen before the loop ends.
    let mut next_check = Instant::now() + IDLE_CHECK;
    let mut ended = false;
    let mut wait = IDLE_CHECK;
    loop {
        match pty.output().recv_timeout(wait) {
            Ok(chunk) => {
                wait = IDLE_CHECK;
                bump(inner, |s| {
                    s.term.feed(&chunk);
                    if !s.subscribers.is_empty() {
                        broadcast(s, &Output::Data(Arc::from(chunk)));
                    }
                });
                if Instant::now() >= next_check && !inner.draining.load(Ordering::Acquire) {
                    if ended {
                        break;
                    }
                    ended = matches!(pty.try_wait(), Ok(Some(_)));
                    next_check = Instant::now() + IDLE_CHECK;
                }
            }
            // Closed: the process side of the terminal is gone (killed or exited).
            Err(RecvTimeoutError::Disconnected) => {
                inner.drained.store(true, Ordering::Release);
                break;
            }
            Err(RecvTimeoutError::Timeout) => {
                settle_quiet(inner);
                if matches!(pty.try_wait(), Ok(Some(_))) && !inner.draining.load(Ordering::Acquire)
                {
                    break;
                }
                if held {
                    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                    wait = next_idle_check(EPOCH.get_or_init(Instant::now).elapsed());
                }
            }
        }
    }
    // Collect everything the process printed, then record how it ended.
    let status = pty.wait().ok();
    program_ended(inner, status);
}

/// The program is gone: its terminal modes go with it (t-12332), then how it ended is recorded. A program that dies with the mouse
/// tracked, the alternate screen up or bracketed paste on (killed, crashed, or one that restores them only on a clean exit) would
/// leave the pane so: the wheel goes nowhere and the screen stays alternate. So the node writes what a terminal's reset leaves, once,
/// through its own emulator and to every window watching, before [`Output::Exited`]; a window that comes later gets the reset modes in
/// its snapshot. Not when the node let go of a held program (`let_go`: a hand-off, or a node that stops and leaves it running): there
/// the program lives on, and the next node takes these modes with it.
fn program_ended(inner: &Inner, status: Option<ExitStatus>) {
    let handed_off = inner.let_go.load(Ordering::Acquire) || inner.draining.load(Ordering::Acquire);
    bump(inner, |s| {
        if !handed_off {
            let modes = s.term.modes();
            let frame = if modes.alt_screen {
                last_frame(s.term.as_ref())
            } else {
                Vec::new()
            };
            let reset = exit_reset(&modes, &frame);
            s.term.feed(reset.as_bytes());
            if !s.subscribers.is_empty() {
                broadcast(s, &Output::Data(Arc::from(reset.as_bytes())));
            }
        }
        // `status` is `None` when the wait itself failed: the reset still applies (nothing reads the terminal any more), and the
        // subscriptions end without an exit, as before.
        s.exit = status;
        if let Some(st) = status {
            broadcast(s, &Output::Exited(st));
        }
    });
    if !handed_off {
        if let Some(wake) = inner.exit_wake.get() {
            wake.notify();
        }
    }
}

/// The rows a program left on the alternate screen, from the first to the last that is not blank, as plain text with no control
/// character (t-12332): its last frame, often its error, which leaving the alternate screen would drop. A cell holds one character,
/// so a combining mark is not kept.
fn last_frame(term: &dyn Terminal) -> Vec<String> {
    let rows: Vec<String> = (0..term.size().rows)
        .map(|r| {
            term.line(r)
                .trim_end()
                .chars()
                .filter(|c| !c.is_control())
                .collect()
        })
        .collect();
    let Some(first) = rows.iter().position(|l| !l.is_empty()) else {
        return Vec::new();
    };
    let last = rows.iter().rposition(|l| !l.is_empty()).unwrap_or(first);
    rows[first..=last].to_vec()
}

/// What a terminal's reset leaves of the modes, as bytes (t-12332): off the alternate screen when it is up, every mode the emulator
/// tracks at its power-on value, and the ones it does not track (mouse 9, the urxvt encoding 1015) off; the cursor shown in its
/// default shape and the pen plain. With no program left, nothing a program switched on can be switched off by mistake (unlike a
/// repaint, [`append_modes`]). Alternate scroll (1007) is the emulator's own and stays; the scroll region stays, since resetting it
/// homes the cursor. `frame`, the alternate screen's last rows ([`last_frame`]), is then written on the main screen as plain lines
/// from a new line, so what the program showed last stays readable there and in the history.
fn exit_reset(m: &Modes, frame: &[String]) -> String {
    let mut out = String::new();
    if m.alt_screen {
        private_mode(&mut out, 1049, false);
    }
    append_modes(
        &mut out,
        &Modes {
            alternate_scroll: m.alternate_scroll,
            ..Modes::default()
        },
    );
    private_mode(&mut out, 9, false);
    private_mode(&mut out, 1015, false);
    private_mode(&mut out, 25, true);
    out.push_str("\x1b[0 q\x1b[0m");
    for line in frame {
        out.push_str("\r\n");
        out.push_str(line);
    }
    if !frame.is_empty() {
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_idle_checks_meet_at_the_next_boundary_without_extending_the_wait() {
        assert_eq!(next_idle_check(Duration::ZERO), IDLE_CHECK);
        for ms in [1, 237, 490, 999] {
            let elapsed = Duration::from_millis(12_000 + ms);
            assert_eq!(elapsed + next_idle_check(elapsed), Duration::from_secs(13));
        }
    }

    /// t-17908: what a window's terminal sends by itself is no typing; a key, a paste or a lone Escape is. Only a focus report leaves a
    /// kept piece the last thing typed.
    #[test]
    fn a_report_of_the_windows_terminal_is_no_typing() {
        for (bytes, wrote) in [
            (&b"x"[..], Wrote::Typed),
            (b"\x1b", Wrote::Typed),
            (b"\x1b[200~hi\x1b[201~", Wrote::Typed),
            (b"\x1b[Ix", Wrote::Typed),
            (b"\x1b[I", Wrote::Focus),
            (b"\x1b[<35;10;4M", Wrote::Report),
            (b"\x1b[12;40R", Wrote::Report),
        ] {
            assert_eq!(Wrote::of(bytes), wrote, "{bytes:?}");
        }
        let line = InputLine::default();
        line.write_as(Wrote::Typed, || {});
        let typed = line.typed.load(Ordering::Relaxed);
        line.write_as(Wrote::Report, || {});
        line.write_as(Wrote::Focus, || {});
        assert!(line
            .write_if_untyped(typed, b"", || true, || Ok(()))
            .is_some());
        assert!(line
            .write_if_untyped(typed, b"", || true, || Ok(()))
            .is_none());
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_persons_key_can_interrupt_reviewed_submission_without_waiting_for_its_echo() {
        let line = Arc::new(InputLine::default());
        let before = *line.write_generation();
        let (paste, res) = line
            .write_if_unchanged(before, b"", || true, || Ok(()))
            .unwrap();
        res.unwrap();
        let other = InputLine::default();
        other.write(|| {});
        assert_eq!(*line.write_generation(), paste);

        let key_line = Arc::clone(&line);
        let (wrote, key_written) = std::sync::mpsc::channel();
        let person = std::thread::spawn(move || key_line.write(|| wrote.send(())));
        key_written.recv_timeout(Duration::from_secs(2)).unwrap();
        person.join().unwrap().unwrap();

        assert!(line
            .write_if_unchanged(
                paste,
                b"",
                || true,
                || -> io::Result<()> { panic!("interleaved Enter") },
            )
            .is_none());
        let current = *line.write_generation();
        assert!(line
            .write_if_unchanged(current, b"", || true, || Ok(()))
            .is_some());
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn cancellation_drops_only_the_queued_payload_and_returns_its_reservation() {
        let line = Arc::new(InputLine::default());
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        let (started, running) = std::sync::mpsc::channel();
        let first = Arc::new(());
        line.enqueue(QueuedWrite {
            bytes: 1,
            job: Box::new(move || {
                started.send(()).unwrap();
                let _ = blocked.recv();
            }),
            tag: Some(Arc::clone(&first)),
        })
        .unwrap();
        running.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            !line.cancel(&first),
            "the worker already owns the first write"
        );

        let payload = Arc::new(vec![b'x'; LINE_BYTES - 1]);
        let observed = Arc::downgrade(&payload);
        let waiting = Arc::new(());
        line.enqueue(QueuedWrite {
            bytes: payload.len(),
            job: Box::new(move || drop(payload)),
            tag: Some(Arc::clone(&waiting)),
        })
        .unwrap();
        assert!(matches!(
            line.push(1, Box::new(|| {})),
            Err(LineError::Full)
        ));
        assert!(line.cancel(&waiting));
        assert!(!line.cancel(&waiting));
        assert!(observed.upgrade().is_none());
        let state = line.state();
        assert_eq!((state.held, state.bytes), (1, 1));
        drop(state);

        let (next, written) = std::sync::mpsc::channel();
        line.push(LINE_BYTES - 1, Box::new(move || next.send(()).unwrap()))
            .unwrap();
        assert!(written.try_recv().is_err());
        drop(release);
        written.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    /// Agora-ac's review of 06f588351: a terminal's input line holds at most [`LINE_JOBS`] writes or [`LINE_BYTES`] not yet done (the
    /// one being written counts); one more is refused at once with nothing queued, the writes run in order, and once they are done the
    /// line takes writes again. A single write into an idle line fits whatever its size.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn an_input_line_is_bounded_runs_in_order_and_takes_writes_again_when_done() {
        let line = Arc::new(InputLine::default());
        let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
        let (ran_tx, ran_rx) = std::sync::mpsc::channel::<usize>();
        // The first write waits for the gate, as a write into a program that does not read does.
        let ran = ran_tx.clone();
        line.push(
            1,
            Box::new(move || {
                let _ = gate_rx.recv();
                let _ = ran.send(0);
            }),
        )
        .unwrap();
        for n in 1..LINE_JOBS {
            let ran = ran_tx.clone();
            line.push(
                1,
                Box::new(move || {
                    let _ = ran.send(n);
                }),
            )
            .unwrap();
        }
        assert!(
            matches!(line.push(1, Box::new(|| {})), Err(LineError::Full)),
            "one write too many"
        );
        gate_tx.send(()).unwrap();
        let order: Vec<usize> = (0..LINE_JOBS)
            .map(|_| ran_rx.recv_timeout(Duration::from_secs(10)).unwrap())
            .collect();
        assert_eq!(order, (0..LINE_JOBS).collect::<Vec<_>>(), "in order");
        // Done (the thread gives each back before it looks for the next): it takes writes again, bytes as well as count.
        let end = Instant::now() + Duration::from_secs(10);
        while line.state().running {
            assert!(Instant::now() < end, "the line never went idle");
            std::thread::yield_now();
        }
        let st = line.state();
        assert_eq!((st.held, st.bytes), (0, 0));
        drop(st);
        let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
        line.push(
            LINE_BYTES * 2,
            Box::new(move || {
                let _ = gate_rx.recv();
            }),
        )
        .unwrap();
        assert!(
            matches!(line.push(1, Box::new(|| {})), Err(LineError::Full)),
            "past the bytes"
        );
        gate_tx.send(()).unwrap();
    }

    fn inner(term: AlacrittyTerminal) -> Arc<Inner> {
        Arc::new(Inner {
            draining: AtomicBool::new(false),
            drained: AtomicBool::new(false),
            let_go: Arc::default(),
            shared: Mutex::new(Shared {
                term: Box::new(term),
                seq: 0,
                exit: None,
                subscribers: Vec::new(),
                waiters: 0,
            }),
            changed: Condvar::new(),
            exit_wake: std::sync::OnceLock::new(),
        })
    }

    #[test]
    fn a_repaint_uses_the_capture_after_the_live_screen_changes() {
        let size = Size { cols: 16, rows: 4 };
        let mut live = AlacrittyTerminal::new(size);
        live.feed("\x1b[?2004h\x1b[?1h\x1b[31m界\x1b[32mX".as_bytes());
        let pen = live.pen();
        let original = inner(live);
        let captured = {
            let mut g = original.lock();
            let (seq, exit) = (g.seq, g.exit);
            Repaint::capture(g.term.as_mut(), seq, exit)
        };

        bump(&original, |s| {
            s.term.feed(b"\x1b[0m\x1b[2J\x1b[?2004l\x1b[?1l")
        });
        let snap = captured.into_snapshot();
        let mut mirror = AlacrittyTerminal::new(size);
        mirror.feed(&snap.to_ansi());
        assert_eq!(mirror.line(0), snap.lines[0]);
        assert_eq!(mirror.line(0), "界X");
        assert_eq!(mirror.pen(), pen);
        assert_eq!(mirror.cursor(), snap.cursor);
        assert_eq!(mirror.modes(), snap.modes);
        assert_ne!(mirror.modes(), original.lock().term.modes());
    }

    /// The repaint of a terminal fed `bytes`, and that terminal.
    fn source(size: Size, bytes: &[u8]) -> (AlacrittyTerminal, String) {
        let mut t = AlacrittyTerminal::new(size);
        t.feed(bytes);
        let r = String::from_utf8_lossy(&repaint_of(&mut t)).into_owned();
        (t, r)
    }

    /// Where `needle` is in `hay`; fails the test when it is missing.
    #[allow(clippy::unwrap_used)]
    fn at(hay: &str, needle: &str) -> usize {
        hay.find(needle)
            .ok_or_else(|| format!("{needle:?} missing from {hay:?}"))
            .unwrap()
    }

    #[test]
    fn repaint_restores_or_clears_the_programs_colour_reports() {
        let size = Size { cols: 16, rows: 4 };
        let (_, on) = source(size, b"\x1b[?2004;2031;1004h");
        at(&on, "\x1b[?2031h");
        let (_, off) = source(size, b"\x1b[?2031h\x1b[?2031l");
        at(&off, "\x1b[?2031l");
        let (_, fresh) = source(size, b"");
        at(&fresh, "\x1b[?2031l");
    }

    /// Every switch the program can make, all on (and an alternate screen with its own text).
    const ALL_ON: &[u8] = b"main\x1b[?1049h\x1b[HALT\x1b[?1002h\x1b[?1006h\x1b[?1004h\x1b[?2031h\x1b[?2004h\x1b[?1h\x1b=\x1b[4h\x1b[20h\x1b[>5u\x1b[5 q\x1b[2;3H";
    /// The opposite of every power-on mode (autowrap and alternate scroll are on at power-on).
    const ALL_OFF: &[u8] = b"\x1b[?7l\x1b[?1007l\x1b[?25l";

    /// A subscriber on `inner`, as a window watching the terminal.
    fn watching(inner: &Inner) -> std::sync::mpsc::Receiver<Output> {
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        inner.lock().subscribers.push(Subscriber {
            tx,
            lagged: Arc::default(),
            closed: Arc::default(),
        });
        rx
    }

    /// t-12332: a program that ends with every mode on (a killed full-screen program) leaves the node's emulator, and a window that
    /// watched it, as a terminal's reset would: the main screen, no mouse, no paste brackets, normal keys, autowrap, the cursor shown in
    /// its default shape, plain text; the reset reaches the window before the exit, once.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_program_that_ends_leaves_no_mode_on() {
        let size = Size { cols: 20, rows: 4 };
        let mut term = AlacrittyTerminal::new(size);
        let power_on = term.modes();
        term.feed(ALL_ON);
        term.feed(ALL_OFF);
        term.feed(b"\x1b[?1015h\x1b[1;31m");
        let mut window = AlacrittyTerminal::new(size);
        window.feed(ALL_ON);
        window.feed(ALL_OFF);
        let alternate_scroll = term.modes().alternate_scroll;
        let inner = inner(term);
        let rx = watching(&inner);

        program_ended(
            &inner,
            Some(ExitStatus {
                code: None,
                signal: Some(9),
            }),
        );

        let Ok(Output::Data(reset)) = rx.try_recv() else {
            panic!("the reset first")
        };
        assert!(matches!(rx.try_recv(), Ok(Output::Exited(_))));
        assert!(rx.try_recv().is_err(), "once");
        window.feed(&reset);
        let want = Modes {
            alternate_scroll,
            ..power_on
        };
        for t in [
            inner.lock().term.as_ref() as &dyn Terminal,
            &window as &dyn Terminal,
        ] {
            assert_eq!(t.modes(), want);
            // The main screen, with the alternate screen's last frame (`ALT`) under what was there.
            assert_eq!((t.line(0), t.line(1)), ("main".into(), "ALT".into()));
            let c = t.cursor();
            assert!(
                c.visible && c.shape == agora_vt::CursorShape::Default && !c.blink,
                "{c:?}"
            );
            assert_eq!(t.pen(), agora_vt::Style::default());
        }
        let text = String::from_utf8_lossy(&reset);
        assert!(text.contains("\x1b[?2031l"), "{text:?}");
        assert!(
            text.contains("\x1b[?1015l") && text.contains("\x1b[?9l"),
            "{text:?}"
        );
        // Nothing to leave: a program that switched nothing on still gets the reset (it cannot tell 9 or 1015), and it changes nothing.
        let plain = inner_plain(size);
        program_ended(&plain, None);
        assert_eq!(plain.lock().term.modes(), power_on);
    }

    /// t-12332: the frame kept on the main screen is the alternate screen's text rows only (no blank rows above or below it), a wide
    /// character whole, and a row that fills the width followed by one line break, not two (autowrap's pending wrap).
    #[test]
    #[allow(clippy::unwrap_used)]
    fn the_kept_frame_is_its_text_rows() {
        let mut term = AlacrittyTerminal::new(Size { cols: 10, rows: 6 });
        term.feed("\x1b[?1049h\x1b[3;1H中 wide\x1b[4;1H0123456789\x1b[5;1Hend".as_bytes());
        assert_eq!(last_frame(&term), ["中 wide", "0123456789", "end"]);
        let inner = inner(term);
        program_ended(&inner, None);
        let g = inner.lock();
        let rows: Vec<String> = (0..6).map(|r| g.term.line(r)).collect();
        assert_eq!(rows, ["", "中 wide", "0123456789", "end", "", ""]);
    }

    fn inner_plain(size: Size) -> Arc<Inner> {
        inner(AlacrittyTerminal::new(size))
    }

    /// t-12332: when the node let go of a held program (a hand-off sets both flags; a node that stops and leaves it running sets only
    /// `let_go`), the program lives on, so its modes stay as they are (the next node's repaint carries them) and no window is told
    /// otherwise. `draining` alone never happens (it is only set with `let_go`); the row only shows either flag is enough.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_program_the_node_let_go_of_keeps_its_modes() {
        for (let_go, draining) in [(true, true), (true, false), (false, true)] {
            let size = Size { cols: 20, rows: 4 };
            let mut term = AlacrittyTerminal::new(size);
            term.feed(ALL_ON);
            let before = term.modes();
            let inner = inner(term);
            let rx = watching(&inner);
            inner.let_go.store(let_go, Ordering::Release);
            inner.draining.store(draining, Ordering::Release);
            program_ended(
                &inner,
                Some(ExitStatus {
                    code: Some(0),
                    signal: None,
                }),
            );
            assert_eq!(
                inner.lock().term.modes(),
                before,
                "let_go {let_go}, draining {draining}"
            );
            assert!(
                matches!(rx.try_recv(), Ok(Output::Exited(_))),
                "no reset before the exit (let_go {let_go}, draining {draining})"
            );
        }
    }

    /// t-12031: a take-up with no snapshot (the node before ended unclean) gets the modes the program set at its start: the file's
    /// modes come first, then what the holder buffered, so the emulator has the alternate screen and the mouse the program asked for
    /// once. A snapshot that did arrive is never doubled with it.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_take_up_without_a_snapshot_gets_the_modes_the_program_set() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let kept = crate::terminal_modes::Kept {
            alt_screen: true,
            mouse: 2,
            encoding: 2,
            ..Default::default()
        };
        let options = TerminalOptions {
            size: Size { cols: 80, rows: 24 },
            scrollback: 100,
        };
        let held = |snapshot: Option<Vec<u8>>, kept: Option<crate::terminal_modes::Kept>| {
            let pty = agora_platform::spawn(&agora_platform::PtyConfig {
                argv: vec![crate::supervisor::fake_agent_bin::path()],
                cwd: None,
                env: Vec::new(),
                cols: 80,
                rows: 24,
                limits: Default::default(),
                sandbox: None,
                identity: None,
                env_remove: Vec::new(),
                pass: None,
                spawned: None,
            })
            .unwrap();
            let t = TerminalHandle::start_held(pty, options, b"buffered", snapshot, true, kept)
                .unwrap();
            let modes = t.snapshot().modes;
            drop(t);
            modes
        };
        let with = held(None, Some(kept));
        assert!(with.alt_screen, "the alternate screen");
        assert_eq!(with.mouse_tracking, MouseTracking::Drag);
        assert_eq!(with.mouse_encoding, MouseEncoding::Sgr);
        let without = held(None, None);
        assert!(!without.alt_screen);
        assert_eq!(without.mouse_tracking, MouseTracking::Off);
        // A snapshot that arrived wins: the file's modes are not fed on top of it.
        let mut earlier = AlacrittyTerminal::new_held(options.size, 0);
        earlier.feed(b"\x1b[?1000h");
        let snapshot = earlier.take_handoff().unwrap();
        let both = held(Some(snapshot), Some(kept));
        assert_eq!(
            both.mouse_tracking,
            MouseTracking::Click,
            "the snapshot's own modes"
        );
        assert!(
            !both.alt_screen,
            "the file's modes are not put on top of a snapshot"
        );
    }

    /// t-13437: a terminal that wrote more than a recording holds (or changed its size too often) is handed over as its screen stands,
    /// again and again: text, styles, modes, cursor, scroll region, and on the main screen its scrollback.
    #[test]
    #[ignore = "a measurement: run it by itself in an optimised build"]
    #[allow(clippy::unwrap_used)]
    fn measure_the_standing_screens_of_40_terminals() {
        let size = Size {
            cols: 200,
            rows: 50,
        };
        let mut terms: Vec<_> = (0..40)
            .map(|_| {
                let mut t =
                    AlacrittyTerminal::new_held(size, TerminalOptions::default().scrollback);
                for n in 0..12_000 {
                    t.feed(
                        format!("\x1b[3{}m{n:>8} \x1b[0m{}\r\n", n % 8, "words ".repeat(18))
                            .as_bytes(),
                    );
                }
                assert!(t.take_handoff().is_none(), "past its recording");
                t
            })
            .collect();
        let start = std::time::Instant::now();
        let bytes: usize = terms
            .iter_mut()
            .map(|t| standing_screen(t).unwrap().len())
            .sum();
        eprintln!(
            "40 standing screens, {} lines of scrollback each: {:?}, {bytes} bytes",
            terms[0].history_len(),
            start.elapsed()
        );
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_terminal_past_its_recording_is_handed_over_as_it_stands() {
        let size = Size { cols: 80, rows: 24 };
        let overflow = |t: &mut AlacrittyTerminal| {
            for n in 0..65 {
                t.resize(Size {
                    cols: 80,
                    rows: 24 + n % 2,
                });
            }
            t.resize(size);
        };
        for alt in [true, false] {
            let mut term = AlacrittyTerminal::new_held(size, 200);
            if alt {
                term.feed(b"under it\x1b[?1049h\x1b[2J\x1b[H");
            } else {
                for n in 0..60 {
                    term.feed(format!("line {n}\r\n").as_bytes());
                }
            }
            overflow(&mut term);
            term.feed(
                "\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[=5;1u\x1b[20;1H\x1b[1;31m› Ask Codex\x1b[0m 漢字\x1b[3;22r\x1b[20;3H\x1b[32m"
                    .as_bytes(),
            );
            assert!(term.take_handoff().is_none(), "the recording is gone");
            let mut again = standing_screen(&mut term).unwrap();
            for _ in 0..2 {
                let mut next = AlacrittyTerminal::from_handoff(again, 200).unwrap();
                assert_eq!(next.size(), term.size());
                for row in 0..size.rows {
                    assert_eq!(next.line(row), term.line(row), "row {row}, alt {alt}");
                    for col in 0..size.cols {
                        assert_eq!(next.cell(row, col), term.cell(row, col), "{row},{col}");
                    }
                }
                assert!(
                    next.line(19).starts_with("› Ask Codex"),
                    "{}",
                    next.line(19)
                );
                assert_eq!(next.modes(), term.modes());
                assert_eq!(next.cursor(), term.cursor());
                assert_eq!(next.margins(), term.margins());
                assert_eq!(next.pen(), term.pen());
                let lines = |t: &AlacrittyTerminal| {
                    (1..=t.history_len())
                        .map(|back| {
                            (0..size.cols)
                                .filter_map(|c| t.history_cell(back, c))
                                .map(|c| c.ch)
                                .collect::<String>()
                        })
                        .collect::<Vec<_>>()
                };
                assert_eq!(lines(&next), lines(&term), "scrollback, alt {alt}");
                if !alt {
                    assert!(next.history_len() > 30, "{}", next.history_len());
                }
                again = next.take_handoff().unwrap();
            }
        }
    }

    /// t-13437: a wide screen whose every cell has a style of its own takes most of a recording. It is still handed over whole, with as
    /// much of the newest scrollback as fits beside it; before, both together passed the cap and nothing was.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_large_screen_is_handed_over_with_the_newest_history_that_fits() {
        let size = Size {
            cols: 400,
            rows: 60,
        };
        let mut term = AlacrittyTerminal::new_held(size, 5_000);
        for n in 0..3_000 {
            term.feed(format!("{n:>6} {}\r\n", "history ".repeat(40)).as_bytes());
        }
        term.feed(b"\x1b[H");
        for row in 1..=size.rows {
            let mut line = format!("\x1b[{row};1H");
            for col in 0..size.cols - 1 {
                let (a, b) = (col % 256, row * 4);
                line.push_str(&format!("\x1b[38;2;{a};{b};201;48;2;{b};{a};102mx"));
            }
            term.feed(line.as_bytes());
        }
        assert!(term.take_handoff().is_none(), "past its recording");
        let given = standing_screen(&mut term).unwrap();
        let next = AlacrittyTerminal::from_handoff(given, 5_000).unwrap();
        for row in 0..size.rows {
            for col in (0..size.cols).step_by(7) {
                assert_eq!(next.cell(row, col), term.cell(row, col), "{row},{col}");
            }
        }
        let kept = next.history_len();
        assert!(kept > 100 && kept < term.history_len(), "{kept} lines");
        for back in [1, kept] {
            assert_eq!(next.history_line(back), term.history_line(back), "{back}");
        }
        // Next to no room: no scrollback at all, never a frame with only its beginning.
        for room in [0, 20] {
            let all = crate::history::HistoryCapture::capture(&term, term.history_len());
            assert!(all.into_frames_within(room).is_empty(), "{room}");
        }
    }

    /// ADR-0100 decision 1: every mode the emulator tracks is written as an explicit set (all on) or reset (all off).
    #[test]
    fn every_tracked_mode_is_set_or_reset_explicitly() {
        let size = Size { cols: 16, rows: 4 };
        let (_, on) = source(size, ALL_ON);
        for seq in [
            "\x1b[?1049h",
            "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1002h",
            "\x1b[?1005l\x1b[?1006l\x1b[?1006h",
            "\x1b[?1004h",
            "\x1b[?1007h",
            "\x1b[?2004h",
            "\x1b[?1h",
            "\x1b=",
            "\x1b[?7h",
            "\x1b[4h",
            "\x1b[20h",
            "\x1b[<32u\x1b[=5;1u",
            "\x1b[2;3H\x1b[?25h\x1b[5 q",
        ] {
            at(&on, seq);
        }
        let (_, off) = source(size, ALL_OFF);
        for seq in [
            "\x1b[?1049l",
            "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1004l",
            "\x1b[?1007l",
            "\x1b[?2004l",
            "\x1b[?1l",
            "\x1b>",
            "\x1b[?7l",
            "\x1b[20l",
            "\x1b[<32u\x1b[=0;1u",
            "\x1b[1;1H\x1b[?25l\x1b[0 q",
        ] {
            at(&off, seq);
        }
        assert!(!off.contains("\x1b[?1000h") && !off.contains("\x1b[?12"));
        // Each mouse mode and encoding on its own.
        for (prog, set) in [
            ("\x1b[?1000h", "\x1b[?1003l\x1b[?1000h"),
            ("\x1b[?1003h", "\x1b[?1003l\x1b[?1003h"),
            ("\x1b[?1005h", "\x1b[?1006l\x1b[?1005h"),
            ("\x1b[4 q", "\x1b[4 q"),
            ("\x1b[1 q", "\x1b[1 q"),
            ("\x1b[6 q", "\x1b[6 q"),
            // A blink with no shape chosen keeps the window's own shape, and mode 12 is never written (see `append_cursor`).
            ("\x1b[?12h", "\x1b[0 q\x1b[0m"),
            ("\x1b[3 q\x1b[0 q", "\x1b[0 q\x1b[0m"),
        ] {
            at(&source(size, prog.as_bytes()).1, set);
        }
    }

    /// t-638: a row's plain trailing blanks are not sent, so a narrower window that shrinks after the repaint keeps the prompt on screen;
    /// blanks with a style (a coloured bar) are kept.
    #[test]
    fn a_repaint_leaves_out_plain_trailing_blanks_and_keeps_styled_ones() {
        let size = Size {
            cols: 178,
            rows: 52,
        };
        let mut term = AlacrittyTerminal::new(size);
        term.feed(b"$ \r\n\x1b[44m    \x1b[0m");
        let r = String::from_utf8_lossy(&repaint_of(&mut term)).into_owned();
        assert!(
            r.contains("\x1b[1;1H$\x1b[0m\x1b[K"),
            "no padding after the prompt: {r:?}"
        );
        assert!(r.contains("44m    "), "the styled blanks stay: {r:?}");
        assert!(
            !r.contains(&" ".repeat(20)),
            "no row is padded to the width: {r:?}"
        );
        // The case of t-638: drawn at the terminal's width, then shrunk to a phone's, the prompt is still on the screen.
        let mut window = AlacrittyTerminal::new(size);
        window.feed(r.as_bytes());
        window.resize(Size { cols: 41, rows: 37 });
        assert!(window.line(0).starts_with('$'), "{:?}", window.line(0));
    }

    /// The order of ADR-0100 decision 1: screen, drawing state, drawing, modes, cursor, pen. On the alternate screen the drawing comes
    /// after entering it, so it lands there and the window's main screen is not overwritten.
    #[test]
    fn the_repaint_enters_the_screen_then_draws_then_sets_modes_cursor_and_pen() {
        let size = Size { cols: 16, rows: 4 };
        let (_, r) = source(size, ALL_ON);
        let order = [
            at(&r, "\x1b[?1049h"),
            at(&r, "\x1b[?6l\x1b[4l\x1b[0m\x1b(B\x0f"),
            at(&r, "\x1b[2J"),
            at(&r, "\x1b[1;1HALT"),
            at(&r, "\x1b[?1000l"),
            at(&r, "\x1b[=5;1u"),
            at(&r, "\x1b[2;3H\x1b[?25h"),
            at(&r, "\x1b[5 q"),
        ];
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?} in {r:?}");
        assert!(r.ends_with("\x1b[0m"), "the pen is last: {r:?}");
        // Fed to a window on its main screen, the drawing is on the alternate screen; leaving it shows the window's own main screen.
        let mut window = AlacrittyTerminal::new(size);
        window.feed(b"window's own");
        window.feed(r.as_bytes());
        assert!(window.modes().alt_screen);
        assert_eq!(window.line(0), "ALT");
        window.feed(b"\x1b[?1049l");
        assert_eq!(window.line(0), "window's own");
    }

    /// A repaint fed to a fresh window, and to one that kept every mode from before (a reconnect: D3), gives the source's modes,
    /// cursor and screen.
    #[test]
    fn a_repaint_reproduces_the_modes_on_a_fresh_and_on_a_stale_window() {
        let size = Size { cols: 16, rows: 4 };
        for bytes in [
            ALL_ON,
            ALL_OFF,
            b"" as &[u8],
            b"x\x1b[?1000h\x1b[?1015h",
            b"\x1b[2;3r\x1b[?6h\x1b[2;3H",
        ] {
            let (mut src, r) = source(size, bytes);
            for stale in [b"" as &[u8], ALL_ON, ALL_OFF, b"\x1b[1;2r\x1b[?6h"] {
                let mut window = AlacrittyTerminal::new(size);
                window.feed(stale);
                window.feed(r.as_bytes());
                let what = format!(
                    "{:?} over {:?}",
                    String::from_utf8_lossy(bytes),
                    String::from_utf8_lossy(stale)
                );
                assert_eq!(window.modes(), src.modes(), "{what}");
                assert_eq!(window.cursor(), src.cursor(), "{what}");
                assert_eq!(window.pen(), src.pen(), "{what}");
                assert_eq!(window.margins(), src.margins(), "{what}");
                for row in 0..size.rows {
                    assert_eq!(window.line(row), src.line(row), "{what}");
                }
            }
        }
    }

    /// A window that kept a scroll region and origin mode from before (a reconnect), and every other mode.
    const STALE_MARGINS: &[u8] = b"\x1b[3;9r\x1b[?6h";

    /// A fresh window and a returning one (stale margins and origin mode, or every mode on), each fed the repaint of `src`.
    fn windows(size: Size, r: &str) -> Vec<(&'static str, AlacrittyTerminal)> {
        [
            ("fresh", b"" as &[u8]),
            ("stale margins", STALE_MARGINS),
            ("all on", ALL_ON),
        ]
        .into_iter()
        .map(|(what, stale)| {
            let mut w = AlacrittyTerminal::new(size);
            w.feed(stale);
            w.feed(r.as_bytes());
            (what, w)
        })
        .collect()
    }

    /// M7.10 (ADR-0100): the scroll region and origin mode are restored, after the modes and before the cursor, whose row is then
    /// relative to the top margin; a fresh and a returning window end with the node's margins, origin mode and cursor.
    #[test]
    fn origin_mode_and_the_scroll_region_are_restored_before_the_cursor() {
        let size = Size { cols: 16, rows: 10 };
        let (_, r) = source(size, b"\x1b[4;8r\x1b[?6h\x1b[2;3H");
        let order = [
            at(&r, "\x1b[?6l\x1b[4l"),
            at(&r, "\x1b[2J"),
            at(&r, "\x1b[?1000l"),
            at(&r, "\x1b[=0;1u"),
            at(&r, "\x1b[4;8r\x1b[?6h\x1b[2;3H\x1b[?25h"),
        ];
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?} in {r:?}");
        // The whole screen is written too, so a returning window's stale margins go; origin mode stays off.
        let (_, plain) = source(size, b"x");
        at(&plain, "\x1b[r\x1b[1;2H");
        assert!(!plain.contains("\x1b[?6h"));
        for prog in [
            &b"\x1b[4;8r\x1b[?6h\x1b[2;3H"[..],
            b"\x1b[4;8r\x1b[5;3H",
            b"\x1b[?6h\x1b[3;2H",
            b"",
        ] {
            let (mut src, r) = source(size, prog);
            for (what, mut window) in windows(size, &r) {
                assert_eq!(window.cursor(), src.cursor(), "{what}");
                assert_eq!(window.modes(), src.modes(), "{what}");
                assert_eq!(window.margins(), src.margins(), "{what}");
            }
        }
    }

    /// The golden test of M7.10: after the repaint, the program's next output (a line feed at the bottom margin, a reverse index at
    /// the top one, origin-relative and absolute cursor moves, printing) lands in every window where it lands on the node.
    #[test]
    fn output_after_the_repaint_lands_where_it_does_on_the_node() {
        let size = Size { cols: 16, rows: 10 };
        let mut prog = Vec::new();
        for row in 1..=10 {
            prog.extend_from_slice(format!("\x1b[{row};1Hrow {row}").as_bytes());
        }
        prog.extend_from_slice(b"\x1b[4;8r\x1b[?6h\x1b[2;3H");
        let live: &[&[u8]] = &[
            b"\x1b[3;5Hmid",
            b"\x1b[5;1Hbottom\n\nX",
            b"\x1b[1;1H\x1bMtop",
            b"\x1b[9;9Hclamped",
            b"\x1b[?6l\x1b[10;1Habs",
            b"\x1b[r\x1b[10;1H\nlast",
        ];
        let (mut src, r) = source(size, &prog);
        let mut wins = windows(size, &r);
        for bytes in live {
            src.feed(bytes);
            for (what, window) in &mut wins {
                window.feed(bytes);
                let step = format!("{what} after {:?}", String::from_utf8_lossy(bytes));
                for row in 0..size.rows {
                    assert_eq!(window.line(row), src.line(row), "row {row}, {step}");
                }
                assert_eq!(window.cursor(), src.cursor(), "{step}");
                assert_eq!(window.margins(), src.margins(), "{step}");
                assert_eq!(window.modes(), src.modes(), "{step}");
            }
        }
    }

    /// The pinned gap: a cursor outside the region under origin mode (DECRC put it there) cannot be addressed under DECOM, so the
    /// repaint leaves origin mode off with the cursor at its absolute row: the cursor and the margins are right, and the program's
    /// next origin-relative move lands absolute in the window.
    #[test]
    fn a_cursor_outside_the_region_under_origin_mode_keeps_origin_off() {
        let size = Size { cols: 16, rows: 10 };
        let (mut src, r) = source(size, b"\x1b[10;2H\x1b7\x1b[4;8r\x1b[?6h\x1b8");
        assert!(src.modes().origin);
        assert_eq!(src.cursor().row, 9);
        assert!(!r.contains("\x1b[?6h"), "{r:?}");
        for (what, mut window) in windows(size, &r) {
            assert_eq!(window.cursor(), src.cursor(), "{what}");
            assert_eq!(window.margins(), src.margins(), "{what}");
            assert!(!window.modes().origin, "{what}");
        }
        src.feed(b"\x1b[1;1H");
        let (_, mut window) = windows(size, &r).remove(0);
        window.feed(b"\x1b[1;1H");
        assert_eq!(src.cursor().row, 3, "relative to the top margin");
        assert_eq!(window.cursor().row, 0, "absolute: origin mode was left off");
    }

    /// An emulator that cannot say where its margins are.
    struct NoMargins(AlacrittyTerminal);

    impl Terminal for NoMargins {
        fn feed(&mut self, bytes: &[u8]) {
            self.0.feed(bytes);
        }
        fn resize(&mut self, size: Size) {
            self.0.resize(size);
        }
        fn size(&self) -> Size {
            self.0.size()
        }
        fn cell(&self, row: u16, col: u16) -> Option<agora_vt::Cell> {
            self.0.cell(row, col)
        }
        fn cursor(&self) -> Cursor {
            self.0.cursor()
        }
        fn pen(&self) -> Style {
            self.0.pen()
        }
        fn modes(&self) -> Modes {
            self.0.modes()
        }
        fn title(&self) -> Option<String> {
            self.0.title()
        }
    }

    /// Without margins both are left alone, as before M7.10: no DECSTBM, origin mode off, the cursor at its absolute row.
    #[test]
    fn an_emulator_without_margins_leaves_them_and_origin_mode_alone() {
        let size = Size { cols: 16, rows: 10 };
        let mut t = NoMargins(AlacrittyTerminal::new(size));
        t.feed(b"\x1b[4;8r\x1b[?6h\x1b[2;3H");
        let r = String::from_utf8_lossy(&repaint_of(&mut t)).into_owned();
        assert!(!r.contains(";8r") && !r.contains(";10r"), "{r:?}");
        assert!(!r.contains("\x1b[?6h"), "{r:?}");
        at(&r, "\x1b[5;3H\x1b[?25h");
    }

    /// A window left in the line-drawing character set (`ESC ( 0`, or G1 shifted out) still draws the repaint's text as text.
    #[test]
    fn a_window_left_in_line_drawing_draws_the_repaint_as_text() {
        let size = Size { cols: 16, rows: 4 };
        let (src, r) = source(size, b"plain text qx");
        for stale in [&b"\x1b(0"[..], b"\x1b)0\x0e"] {
            let mut window = AlacrittyTerminal::new(size);
            window.feed(stale);
            window.feed(r.as_bytes());
            assert_eq!(window.line(0), src.line(0));
            window.feed(b"\r\nqx");
            assert_eq!(window.line(1), "qx", "live output after it is ASCII too");
        }
    }

    /// The pinned limitation of the keyboard flags (ADR-0100 known gaps): the repaint carries the current flags, not the program's
    /// stack, so when the program pops after a late attach, the node goes back to the flags below and the window to none.
    #[test]
    fn a_keyboard_pop_after_a_late_attach_still_diverges() {
        let size = Size { cols: 16, rows: 4 };
        let (mut src, r) = source(size, b"\x1b[>1u\x1b[>3u");
        let mut window = AlacrittyTerminal::new(size);
        window.feed(r.as_bytes());
        assert_eq!(window.modes().keyboard_flags, 3, "the current flags arrive");
        src.feed(b"\x1b[<u");
        window.feed(b"\x1b[<u");
        assert_eq!(src.modes().keyboard_flags, 1);
        assert_eq!(
            window.modes().keyboard_flags,
            0,
            "the stack below is not carried"
        );
    }

    /// A window's screen and history as text, and its cursor.
    fn seen(t: &AlacrittyTerminal) -> (Vec<String>, Vec<String>, (u16, u16)) {
        let screen = (0..t.size().rows).map(|r| t.line(r)).collect();
        let history = (1..=t.history_len())
            .rev()
            .map(|b| t.history_line(b))
            .collect();
        let c = t.cursor();
        (screen, history, (c.row, c.col))
    }

    /// Feeds a repaint to a window as the terminal client's pane does (`PaneFeed::paint` in `agora-tui`): this emulator keeps a row of
    /// a fresh screen's clear (`CSI 2 J`) in its history, which the pane drops (xterm.js keeps none).
    fn show(window: &mut AlacrittyTerminal, repaint: &[u8]) {
        let no_history = window.history_len() == 0;
        window.feed(repaint);
        if no_history {
            window.feed(b"\x1b[3J");
        }
    }

    /// The screen's text as a copy gives it: the rows a wrap joins as one line, with the line's trailing blanks left out.
    fn copied(t: &AlacrittyTerminal) -> Vec<String> {
        let mut lines = vec![String::new()];
        for row in 0..t.size().rows {
            let mut cells = String::new();
            for col in 0..t.size().cols {
                match t.cell(row, col) {
                    Some(c) if !c.spacer => cells.push(c.ch),
                    _ => {}
                }
            }
            if let Some(line) = lines.last_mut() {
                line.push_str(&cells);
            }
            if !t.wrapped(row) {
                lines.push(String::new());
            }
        }
        lines.iter().map(|l| l.trim_end().to_string()).collect()
    }

    /// t-5171 (ADR-0100 Amendment A): a line the program wrote past the right edge comes back from the repaint as one line. A window
    /// fed the repaint and then made wider or narrower shows what a window fed the program's own bytes shows: the line rewrapped at the
    /// new width, not cut into rows. The cases: a plain line over three rows, a double-width character that did not fit in the last
    /// column (the terminal left that column blank and wrapped it), and a row that ends exactly at the last column followed by a line
    /// break (a deferred wrap that never happened: no row is joined and no blank row added), a wrap onto a row holding only a blank,
    /// and a wrapped line at the bottom of a scroll region a window kept from before (a reconnect).
    #[test]
    fn a_repaint_keeps_a_wrapped_line_one_line_when_the_window_resizes() {
        let size = Size { cols: 60, rows: 10 };
        let long: String = (0..150u8).map(|i| char::from(b'a' + i % 26)).collect();
        let wide = format!("{}\u{6f22}\u{5b57} after", "x".repeat(59));
        let exact = format!("{}\r\nnext", "y".repeat(60));
        for program in [
            format!("$ {long}\r\n$ "),
            format!("$ \x1b[1;32m{long}\x1b[0m\r\n$ "),
            format!("{wide}\r\n$ "),
            format!("{exact}\r\n$ "),
            // A wrap onto a row that holds only a blank, and onto one the program erased after it wrapped.
            format!("{} \r\n$ ", "z".repeat(60)),
            format!("{}\r\x1b[K\r\n$ ", "z".repeat(61)),
            // A wrapped line from the fifth row on, drawn in a window that still has a scroll region over rows 1-5 from before.
            format!("1\r\n2\r\n3\r\n4\r\n{long}\r\n$ "),
        ] {
            let mut node = AlacrittyTerminal::new(size);
            node.feed(program.as_bytes());
            let r = repaint_of(&mut node);
            for stale in [&b""[..], b"\x1b[1;5r"] {
                for cols in [60, 90, 45, 200] {
                    let to = Size { cols, rows: 10 };
                    let mut direct = AlacrittyTerminal::new(size);
                    direct.feed(program.as_bytes());
                    direct.resize(to);
                    let mut window = AlacrittyTerminal::new(size);
                    window.feed(stale);
                    show(&mut window, &r);
                    window.resize(to);
                    assert_eq!(
                        seen(&window),
                        seen(&direct),
                        "{program:?} after {stale:?} at {cols} columns"
                    );
                    // A copy gives the same text: the space that carries the cursor onto a blank continuation is not text.
                    assert_eq!(
                        copied(&window),
                        copied(&direct),
                        "{program:?} copied after {stale:?} at {cols} columns"
                    );
                }
                // Fed twice (the terminal client re-feeds the repaint when its size arrives), the screen and cursor are the same.
                let mut twice = AlacrittyTerminal::new(size);
                twice.feed(stale);
                twice.feed(&r);
                twice.feed(&r);
                let (screen, _, cursor) = seen(&twice);
                let (want, _, at) = seen(&node);
                assert_eq!(
                    (screen, cursor),
                    (want, at),
                    "{program:?} fed twice after {stale:?}"
                );
            }
        }
    }

    /// t-5171: the drawing needs autowrap on and the whole screen as the scroll region, so it sets both, and after it the window has
    /// the program's own again: autowrap off and a 3;10 region stay so, with a wrapped line the program wrote before it switched.
    #[test]
    fn a_repaint_puts_back_the_programs_autowrap_and_margins_after_drawing_its_wraps() {
        let size = Size { cols: 60, rows: 12 };
        let long: String = (0..150u8).map(|i| char::from(b'a' + i % 26)).collect();
        for program in [
            format!("$ {long}\r\n\x1b[?7l\x1b[3;10r\x1b[5;1H"),
            format!("$ {long}\r\n\x1b[3;10r\x1b[?6h\x1b[2;1H"),
            format!("\x1b[3;10r\x1b[9;1H{long}\x1b[?7l"),
        ] {
            let mut node = AlacrittyTerminal::new(size);
            node.feed(program.as_bytes());
            let r = repaint_of(&mut node);
            for stale in [&b""[..], b"\x1b[1;5r"] {
                let mut window = AlacrittyTerminal::new(size);
                window.feed(stale);
                show(&mut window, &r);
                assert_eq!(window.modes(), node.modes(), "{program:?} after {stale:?}");
                assert_eq!(
                    window.margins(),
                    node.margins(),
                    "{program:?} after {stale:?}"
                );
                assert_eq!(seen(&window), seen(&node), "{program:?} after {stale:?}");
                assert_eq!(
                    copied(&window),
                    copied(&node),
                    "{program:?} after {stale:?}"
                );
            }
        }
    }

    /// The terminal client re-feeds the last repaint when its size arrives (`agora-tui` `preview.rs`): a second feed changes nothing.
    #[test]
    fn feeding_the_repaint_twice_changes_nothing() {
        let size = Size { cols: 16, rows: 4 };
        for bytes in [ALL_ON, ALL_OFF] {
            let (_, r) = source(size, bytes);
            let mut once = AlacrittyTerminal::new(size);
            once.feed(r.as_bytes());
            let mut twice = AlacrittyTerminal::new(size);
            twice.feed(r.as_bytes());
            twice.feed(r.as_bytes());
            assert_eq!(twice.modes(), once.modes());
            assert_eq!(twice.cursor(), once.cursor());
            assert_eq!(twice.bottom_lines(4), once.bottom_lines(4));
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn an_update_wakes_every_registered_snapshot_waiter() {
        let handle = TerminalHandle {
            inner: inner(AlacrittyTerminal::new(Size { cols: 16, rows: 4 })),
            control: None,
            pid: 0,
            launch: 0,
            started: None,
            thread: None,
            held: false,
            launch_file: None,
            held_confined: None,
            kept: None,
            unconfined_kept: None,
            scoped_at: None,
            inputs: Arc::default(),
            line: Arc::default(),
            report_token: None,
            open_only: None,
            host_protocol: None,
            taken_up: false,
            native_session_hooks: None,
            listed: None,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            for _ in 0..2 {
                let (tx, handle) = (tx.clone(), &handle);
                scope.spawn(move || {
                    tx.send(handle.wait_change(0, Duration::from_secs(10)).seq)
                        .unwrap();
                });
            }
            let until = Instant::now() + Duration::from_secs(3);
            while handle.inner.lock().waiters < 2 {
                assert!(Instant::now() < until);
                std::thread::yield_now();
            }
            bump(&handle.inner, |_| {});
            for _ in 0..2 {
                assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), 1);
            }
        });
        assert_eq!(handle.inner.lock().waiters, 0);
    }

    /// G003: a frame drawn inside a synchronized update the program never ends, and followed by nothing, reaches the screen once the
    /// update's timeout is over and the program stays quiet, and wakes a waiter (detection) then; nothing changes before the timeout,
    /// and a quiet terminal with nothing held never counts as a change.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_held_frame_reaches_the_screen_while_the_program_is_quiet() {
        let handle = TerminalHandle {
            inner: inner(AlacrittyTerminal::new(Size { cols: 20, rows: 3 })),
            control: None,
            pid: 0,
            launch: 0,
            started: None,
            thread: None,
            held: false,
            launch_file: None,
            held_confined: None,
            kept: None,
            unconfined_kept: None,
            scoped_at: None,
            inputs: Arc::default(),
            line: Arc::default(),
            report_token: None,
            open_only: None,
            host_protocol: None,
            taken_up: false,
            native_session_hooks: None,
            listed: None,
        };
        let inner = &handle.inner;
        settle_quiet(inner);
        assert_eq!(inner.lock().seq, 0, "nothing held: no change");
        bump(inner, |s| s.term.feed(b"\x1b[?2026hAllow? [y/n]"));
        settle_quiet(inner);
        let held = snapshot_of(&inner.lock());
        assert_eq!(
            (held.seq, held.lines[0].as_str()),
            (1, ""),
            "held while the update may still end"
        );

        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let (tx, handle) = (tx.clone(), &handle);
            scope.spawn(move || {
                tx.send(handle.wait_change(1, Duration::from_secs(10)))
                    .unwrap();
            });
            let until = Instant::now() + Duration::from_secs(3);
            while inner.lock().waiters < 1 {
                assert!(Instant::now() < until);
                std::thread::yield_now();
            }
            // The backend's synchronized update timeout is 150 ms.
            std::thread::sleep(Duration::from_millis(400));
            settle_quiet(inner);
            let woke = rx.recv_timeout(Duration::from_secs(3)).unwrap();
            assert_eq!((woke.seq, woke.lines[0].as_str()), (2, "Allow? [y/n]"));
        });
        settle_quiet(inner);
        assert_eq!(inner.lock().seq, 2, "applied once: no further change");
    }

    #[test]
    fn f421_snapshot_and_margins_u16_max_no_overflow() {
        let snap = Snapshot {
            seq: 0,
            size: Size {
                cols: u16::MAX,
                rows: u16::MAX,
            },
            lines: vec![],
            cursor: Cursor {
                row: u16::MAX,
                col: u16::MAX,
                visible: true,
                shape: CursorShape::Default,
                blink: false,
            },
            modes: Modes::default(),
            title: None,
            exit: None,
            repaint: None,
        };
        let ansi = String::from_utf8_lossy(&snap.to_ansi()).into_owned();
        assert!(ansi.contains("65535;65535H"));
        let mut out = String::new();
        let _ = append_margins(
            &mut out,
            Some(Margins {
                top: 1,
                bottom: u16::MAX,
            }),
            u16::MAX,
            false,
            snap.cursor,
        );
        assert!(out.contains("2;65535r"));
    }

    #[test]
    fn attaching_exit_wake_to_an_already_ended_terminal_notifies_once() {
        let term = AlacrittyTerminal::new(Size { cols: 80, rows: 24 });
        let i = inner(term);
        program_ended(
            &i,
            Some(ExitStatus {
                code: Some(0),
                signal: None,
            }),
        );
        let wake = Arc::new(crate::wake::SuperviseWake::new());
        wake.register(std::thread::current());
        let mut last = None;
        attach_exit_wake(&i, &wake);
        assert!(wake.wait_timeout(Duration::from_millis(50), &mut last));
        // Second attach is ignored (OnceLock) and does not notify again.
        attach_exit_wake(&i, &wake);
        assert!(!wake.wait_timeout(Duration::from_millis(20), &mut last));
    }

    #[test]
    fn draft_state_tracks_enter_paste_and_split_markers() {
        type DraftCase<'a> = (&'a str, &'a [(&'a [u8], bool)]);
        let cases: &[DraftCase<'_>] = &[
            ("plain enter", &[(b"\r", false)]),
            ("abc + enter", &[(b"abc\r", false)]),
            ("newline", &[(b"a\nb", true)]),
            ("esc cr (shift+enter)", &[(b"\x1b\r", true)]),
            ("paste with cr inside", &[(b"\x1b[200~a\rb\x1b[201~", true)]),
            ("paste + enter", &[(b"\x1b[200~a\rb\x1b[201~\r", false)]),
            ("enter then abc", &[(b"\rabc", true)]),
            (
                "split paste across 3 packets",
                &[(b"\x1b[200~", true), (b"hi\r", true), (b"x\x1b[201~", true)],
            ),
            (
                "split paste then enter",
                &[
                    (b"\x1b[200~hi", true),
                    (b"\r\x1b[201~", true),
                    (b"\r", false),
                ],
            ),
            (
                "split marker itself",
                &[(b"\x1b[2", true), (b"00~hi\r\x1b[20", true), (b"1~", true)],
            ),
        ];
        for (name, steps) in cases {
            let mut d = DraftState::default();
            for (i, (c, want_draft)) in steps.iter().enumerate() {
                d.record(i as u64 + 1, c);
                assert_eq!(d.at.is_some(), *want_draft, "{name} step {i}: {d:?}");
            }
        }
    }

    #[test]
    fn draft_snap_blocks_a_plus_x_plus_b_and_late_keys() {
        // Prompt A written at gen 10.
        let mut d = DraftState {
            last_node_write: 10,
            ..Default::default()
        };
        let snap_while_typing = DraftSnap {
            at: None,
            node_write: 10,
            typing: true,
        };
        // No key yet: allowed.
        assert!(!snap_while_typing.blocked_by(&d));
        // Person types `x` at gen 11 while A is in flight -> B must be blocked.
        d.record(11, b"x");
        assert!(snap_while_typing.blocked_by(&d));
        // Older key (gen 5 <= 10) must not block when typing.
        d.at = Some(5);
        assert!(!snap_while_typing.blocked_by(&d));
        // When not typing, any change since look blocks.
        let snap_idle = DraftSnap {
            at: None,
            node_write: 10,
            typing: false,
        };
        assert!(snap_idle.blocked_by(&d));
        // Failed enter leaves draft set.
        d.at = Some(12);
        d.record_enter_ok(b"\x1b\r");
        assert_eq!(d.at, Some(12));
        d.record_enter_ok(b"\r");
        assert_eq!(d.at, None);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn failed_enter_write_leaves_draft_mark_set() {
        let line = InputLine::default();
        line.write_as_draft(Wrote::Typed, b"draft", || Ok(()))
            .unwrap();
        let before = line.draft().at;
        assert!(before.is_some());
        let err = line.write_as_draft(Wrote::Typed, b"\r", || {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        });
        assert!(err.is_err());
        assert_eq!(line.draft().at, before);
        // Once Enter actually succeeds, the mark clears.
        line.write_as_draft(Wrote::Typed, b"\r", || Ok(())).unwrap();
        assert_eq!(line.draft().at, None);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn late_key_between_look_and_write_blocks_write_with_typing_false() {
        let line = InputLine::default();
        // Look while idle: no draft, typing = false.
        let snap = {
            let d = line.draft();
            DraftSnap {
                at: d.at,
                node_write: d.last_node_write,
                typing: false,
            }
        };
        assert_eq!(snap.at, None);
        // Late key arrives between the look and the write.
        line.write_as_draft(Wrote::Typed, b"x", || Ok(())).unwrap();
        assert!(line.draft().at.is_some());
        // The check under `writer` (same condition as `InputHandle::write_typed_checked`) refuses without running the write.
        let mut wrote = false;
        let refused = {
            let _writer = line.write_generation();
            if snap.blocked_by(&line.draft()) {
                None
            } else {
                wrote = true;
                Some(())
            }
        };
        assert_eq!(refused, None);
        assert!(!wrote);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn write_next_updates_draft_before_releasing_writer() {
        let line = Arc::new(InputLine::default());
        line.write_as_draft(Wrote::Typed, b"draft", || Ok(()))
            .unwrap();
        assert!(line.draft().at.is_some());
        let (entered, in_write) = std::sync::mpsc::channel();
        let (go, release) = std::sync::mpsc::channel();
        let line_a = Arc::clone(&line);
        let node = std::thread::spawn(move || {
            let guard = line_a.write_generation();
            let (gen, res) = line_a.write_next(guard, b"\r", true, || {
                entered.send(()).unwrap();
                release.recv().unwrap();
                Ok(())
            });
            res.unwrap();
            gen
        });
        in_write.recv_timeout(Duration::from_secs(2)).unwrap();
        let line_b = Arc::clone(&line);
        let person = std::thread::spawn(move || {
            line_b
                .write_as_draft(Wrote::Typed, b"x", || Ok(()))
                .unwrap();
        });
        // Give the person's thread a moment to block on `writer`.
        std::thread::sleep(Duration::from_millis(20));
        go.send(()).unwrap();
        let node_gen = node.join().unwrap();
        person.join().unwrap();
        let d = line.draft();
        assert_eq!(d.last_node_write, node_gen);
        // Because `write_next` cleared the old draft before releasing `writer`, the person's `x` stands after `node_gen`.
        assert!(d.at.is_some_and(|at| at > node_gen), "{d:?}");
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn prompt_start_only_one_side_wins() {
        let s = PromptStart::new();
        assert!(s.try_give_up());
        assert!(!s.try_begin());
        assert!(!s.is_draft());

        let s2 = PromptStart::new();
        assert!(s2.try_begin());
        assert!(!s2.try_give_up());
        assert!(!s2.is_draft());

        let s3 = PromptStart::new();
        s3.mark_draft();
        assert!(s3.is_draft());
        assert!(!s3.try_give_up());
        assert!(!s3.try_begin());
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn stuck_writer_give_up_writes_no_prompt_bytes() {
        let line = Arc::new(InputLine::default());
        let start = Arc::new(PromptStart::new());
        let (in_key, key_entered) = std::sync::mpsc::channel();
        let (go, release) = std::sync::mpsc::channel();
        let line_k = Arc::clone(&line);
        let holder = std::thread::spawn(move || {
            line_k
                .write_as_draft(Wrote::Typed, b"x", || {
                    in_key.send(()).unwrap();
                    release.recv().unwrap();
                    Ok(())
                })
                .unwrap();
        });
        key_entered.recv_timeout(Duration::from_secs(2)).unwrap();
        let wrote = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (line_p, start_p, wrote_p) =
            (Arc::clone(&line), Arc::clone(&start), Arc::clone(&wrote));
        let prompt = std::thread::spawn(move || {
            line_p.write_typed_checked_line(b"hello", None, Some(&start_p), || {
                wrote_p.store(true, Ordering::SeqCst);
                Ok(())
            })
        });
        // Give the prompt thread a moment to block on `writer`.
        std::thread::sleep(Duration::from_millis(30));
        // Sender times out and gives up while the prompt is still waiting for `writer`.
        assert!(start.try_give_up());
        go.send(()).unwrap();
        holder.join().unwrap();
        assert_eq!(prompt.join().unwrap().unwrap(), None);
        assert!(!wrote.load(Ordering::SeqCst));
    }
}
