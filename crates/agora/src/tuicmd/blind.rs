//! What is typed while nobody can see a live screen (F518222): between a lost link and the first frame drawn from the new one. None of
//! it is ever acted on, neither as typing for an agent nor as one of this client's own keys: the screen it was meant for may ask
//! something else by now, and a late Enter can do harm. Only the quit key counts. Nothing typed is kept, only that something was.

use super::*;

/// How long a paste may stay quiet before its end is no longer waited for (a terminal that never sends the end marker must not take the
/// keyboard away for good).
const PASTE_QUIET: Duration = Duration::from_secs(2);

/// How long after the first snapshot the keyboard comes back although the pane in front has shown no screen.
pub(super) const PANE_PATIENCE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct Blind {
    on: bool,
    /// Reads whole keys and pastes, so the end never falls inside one: the rest of a paste would be typed as text.
    parser: Parser,
    typed: bool,
    last_byte: Option<Instant>,
}

impl Blind {
    /// The link is lost. `half`: what the reader before had read of a sequence.
    pub(super) fn start(&mut self, half: Parser) {
        if !self.on {
            *self = Blind {
                on: true,
                last_byte: (!half.is_idle()).then(Instant::now),
                parser: half,
                typed: false,
            };
        }
    }

    pub(super) fn on(&self) -> bool {
        self.on
    }

    /// Takes what was typed and throws it away. Whether `quit` knew one of its keys as the one that leaves the client: a key only,
    /// never a byte inside a paste.
    pub(super) fn read(
        &mut self,
        rx: &mpsc::Receiver<u8>,
        now: Instant,
        quit: &mut dyn FnMut(&Key) -> bool,
    ) -> bool {
        let bytes: Vec<u8> = rx.try_iter().collect();
        self.take(&bytes, now, quit)
    }

    fn take(&mut self, bytes: &[u8], now: Instant, quit: &mut dyn FnMut(&Key) -> bool) -> bool {
        let events = if bytes.is_empty() {
            let quiet = self
                .last_byte
                .map_or(Duration::MAX, |t| now.saturating_duration_since(t));
            let enough = if self.parser.in_paste() {
                PASTE_QUIET
            } else {
                KEY_GAP
            };
            if self.parser.is_idle() || quiet < enough {
                return false;
            }
            self.parser.flush()
        } else {
            self.last_byte = Some(now);
            self.parser.push(bytes)
        };
        let mut leave = false;
        for ev in &events {
            match ev {
                AppEvent::Key(k) => {
                    self.typed = true;
                    leave |= quit(k);
                }
                AppEvent::Paste(_) => self.typed = true,
                _ => {}
            }
        }
        leave
    }

    /// Waits up to `wait` with the link away, as [`Blind::read`]: returns early, and true, for the quit key or a terminal that is gone.
    pub(super) fn wait(
        &mut self,
        rx: &mpsc::Receiver<u8>,
        wait: Duration,
        quit: &mut dyn FnMut(&Key) -> bool,
    ) -> bool {
        let until = Instant::now() + wait;
        loop {
            if self.read(rx, Instant::now(), quit) || terminal_gone() {
                return true;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            std::thread::sleep(left.min(Duration::from_millis(50)));
        }
    }

    /// The person sees a live screen: the keyboard counts again, unless a key or paste is only half read. Whether anything was thrown
    /// away; `None`: not yet.
    pub(super) fn end(&mut self) -> Option<bool> {
        if !self.on || !self.parser.is_idle() {
            return None;
        }
        self.on = false;
        Some(std::mem::take(&mut self.typed))
    }
}

/// The plain list's quit keys.
pub(super) fn plain_quit(k: &Key) -> bool {
    matches!(k, Key::Ctrl('c') | Key::Char('q'))
}

/// The console's quit keys as they are where its keyboard was: an agent's tab has none of its own (each key there is the agent's), so
/// it is left first, as always. `None` ends nothing: the shell itself does not change.
pub(super) struct QuitKeys {
    list: bool,
    tab: bool,
    palette: bool,
    chord: Option<(agora_tui::keys::strokes::Stroke, Instant)>,
}

impl QuitKeys {
    pub(super) fn new(app: &App) -> Self {
        QuitKeys {
            list: app.focus == agora_tui::app::Focus::Tree,
            tab: app.focus == agora_tui::app::Focus::Terminal,
            palette: app.palette.is_some(),
            chord: None,
        }
    }

    pub(super) fn is(&mut self, app: &App, k: &Key) -> bool {
        if self.palette {
            self.palette = *k != Key::Esc;
            return false;
        }
        if self.tab {
            if matches!(
                k,
                Key::Ctrl(agora_tui::app::DETACH) | Key::F(agora_tui::app::BACK)
            ) {
                (self.tab, self.list) = (false, true);
            }
            return false;
        }
        let stroke = agora_tui::keys::strokes::stroke_of(k);
        let press = app.keys.press(
            stroke.as_ref(),
            self.list,
            false,
            Instant::now(),
            &mut self.chord,
        );
        match press {
            agora_tui::keys::Press::Run(act) => act == agora_tui::keys::commands::Act::Quit,
            agora_tui::keys::Press::Pass => *k == Key::Ctrl('c'),
            _ => false,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn lost() -> Blind {
        let mut b = Blind::default();
        b.start(Parser::default());
        b
    }

    #[test]
    fn nothing_typed_blind_is_acted_on_and_only_a_quit_key_counts() {
        let now = Instant::now();
        let mut b = lost();
        assert!(!b.take(b"y\r", now, &mut plain_quit));
        assert_eq!(b.end(), Some(true));
        assert_eq!(b.end(), None, "it ended");
        let mut b = lost();
        assert!(b.take(b"yq", now, &mut plain_quit));
        let mut b = lost();
        assert!(!b.take(b"\x1b[<35;3;4M", now, &mut plain_quit));
        assert_eq!(b.end(), Some(false), "the pointer moved, nothing was typed");
    }

    #[test]
    fn a_paste_over_the_edge_goes_whole_and_quits_nothing() {
        let now = Instant::now();
        let mut b = lost();
        assert!(!b.take(b"\x1b[200~one\rq\x03", now, &mut plain_quit));
        assert_eq!(b.end(), None, "half a paste");
        // A pause inside it is no end.
        let later = now + PASTE_QUIET - Duration::from_millis(1);
        assert!(!b.take(b"", later, &mut plain_quit));
        assert_eq!(b.end(), None);
        assert!(!b.take(b"two\r\x1b[20", later, &mut plain_quit));
        assert_eq!(b.end(), None, "half its end marker");
        assert!(!b.take(b"1~", later, &mut plain_quit));
        assert_eq!(b.end(), Some(true));
    }

    #[test]
    fn an_abandoned_paste_gives_the_keyboard_back_only_after_a_full_quiet_interval() {
        let now = Instant::now();
        let mut b = lost();
        b.take(b"\x1b[200~one", now, &mut plain_quit);
        let last = now + PASTE_QUIET - Duration::from_millis(1);
        b.take(b"more", last, &mut plain_quit);
        b.take(
            b"",
            last + PASTE_QUIET - Duration::from_millis(1),
            &mut plain_quit,
        );
        assert_eq!(b.end(), None);
        b.take(b"", last + PASTE_QUIET, &mut plain_quit);
        assert_eq!(b.end(), Some(true));
    }

    #[test]
    fn an_escape_sequence_over_the_edge_goes_whole() {
        let now = Instant::now();
        // Its first byte was read while the link was still there.
        let mut half = Parser::default();
        assert!(half.push(b"\x1b").is_empty());
        let mut b = Blind::default();
        b.start(half);
        assert_eq!(b.end(), None);
        b.take(b"[A", now, &mut plain_quit);
        assert_eq!(b.end(), Some(true));
        // A lone Esc does not wait for ever.
        let mut b = lost();
        b.take(b"\x1b", now, &mut plain_quit);
        assert_eq!(b.end(), None);
        b.take(b"", now + KEY_GAP, &mut plain_quit);
        assert_eq!(b.end(), Some(true));
    }

    #[test]
    fn a_second_failed_try_keeps_what_the_first_one_read() {
        let mut b = lost();
        b.take(b"x\x1b[200~a", Instant::now(), &mut plain_quit);
        b.start(Parser::default());
        assert_eq!(b.end(), None);
        b.take(b"\x1b[201~", Instant::now(), &mut plain_quit);
        assert_eq!(b.end(), Some(true));
    }

    #[test]
    fn an_agents_tab_is_left_before_a_key_quits() {
        let mut app = App::default();
        app.focus = agora_tui::app::Focus::Terminal;
        let mut q = QuitKeys::new(&app);
        for k in [Key::Char('q'), Key::Ctrl('c'), Key::Enter] {
            assert!(!q.is(&app, &k), "{k:?} is the agent's");
        }
        assert!(!q.is(&app, &Key::Ctrl(agora_tui::app::DETACH)));
        assert!(q.is(&app, &Key::Char('q')));
        app.focus = agora_tui::app::Focus::Tree;
        let mut q = QuitKeys::new(&app);
        assert!(!q.is(&app, &Key::Char('y')));
        assert!(q.is(&app, &Key::Ctrl('c')));
    }
}
