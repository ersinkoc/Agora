//! t-12031: the modes a held terminal's program set, kept in a small file of the node's own, for a node that ends without a clean
//! handoff (killed, crashed): its successor takes the terminal up with only the holder's buffered bytes, and a full-screen program
//! such as WrongStack's TUI asked for the alternate screen and mouse reports once, at its start, and never again.
//!
//! The node's emulator already follows every byte, so nothing is parsed here and nothing runs on the PTY path: the supervision tick
//! reads the emulator's [`Modes`] and writes this file when the closed set below changed. At a take-up with no snapshot the file, if it
//! names the same run, becomes a short preamble fed before the holder's bytes. The file holds numbers only, the preamble is made from
//! a fixed table, and a program's bytes are never kept or replayed through it.

use std::path::{Path, PathBuf};

use agora_vt::{Modes, MouseEncoding, MouseTracking};

/// The folder under the node's data folder.
const FOLDER: &str = "terminal-modes";
/// A file longer than this is not ours.
const MAX_FILE: usize = 128;
const VERSION: &str = "v1";

/// The modes a take-up restores: a closed set, each a few values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Kept {
    /// 1049.
    pub alt_screen: bool,
    /// 0 none, 1 = 1000, 2 = 1002, 3 = 1003.
    pub mouse: u8,
    /// 0 default, 1 = 1005, 2 = 1006.
    pub encoding: u8,
    /// 1007.
    pub alternate_scroll: bool,
    /// 1004.
    pub focus: bool,
    /// 2004.
    pub paste: bool,
    /// DECCKM (1).
    pub cursor_keys: bool,
}

impl Kept {
    /// What the emulator says its program set.
    pub fn of(m: &Modes) -> Self {
        Self {
            alt_screen: m.alt_screen,
            mouse: match m.mouse_tracking {
                MouseTracking::Off => 0,
                MouseTracking::Click => 1,
                MouseTracking::Drag => 2,
                MouseTracking::Motion => 3,
            },
            encoding: match m.mouse_encoding {
                MouseEncoding::Default => 0,
                MouseEncoding::Utf8 => 1,
                MouseEncoding::Sgr => 2,
            },
            alternate_scroll: m.alternate_scroll,
            focus: m.focus_reporting,
            paste: m.bracketed_paste,
            cursor_keys: m.application_cursor,
        }
    }

    /// Whether a program that sets none of these needs no file at all: the alternate screen, a mouse, bracketed paste, application
    /// cursor keys, or focus reporting where the PTY does not turn it on itself. (1007 alone is the emulator's own default and says
    /// nothing.)
    pub fn is_quiet(&self) -> bool {
        self.is_quiet_where(agora_platform::PTY_SETS_FOCUS_REPORTING)
    }

    /// [`Self::is_quiet`] where the PTY does (`pty_sets_focus`) or does not turn focus reporting on for every program. Where it does
    /// (a Windows pseudo console, t-12031, WHITE), 1004 alone says nothing: counted, no held terminal there would ever be quiet, and a
    /// take-up's emulator that saw only that would write over the file it needs; kept with the others, it is replayed. Elsewhere it is
    /// the program's own and is kept alone too, so a program that asked only for focus events gets them after a take-up (t-12310).
    ///
    /// A known limit, harmless: on Windows such a program loses its focus events after an unclean take-up. The pseudo console sends its
    /// own `?1004h` first, passes a program's on and never its `?1004l` (t-12320), so a way would be to count a `?1004h` that comes after
    /// its first output, and never to write a focus-only file over a richer one.
    fn is_quiet_where(&self, pty_sets_focus: bool) -> bool {
        !(self.alt_screen
            || self.mouse != 0
            || self.encoding != 0
            || self.paste
            || self.cursor_keys
            || (self.focus && !pty_sets_focus))
    }

    /// The bytes that put a blank emulator in these modes, from a fixed table: the alternate screen first (it saves the cursor and
    /// shows an empty screen, which the replay after it then fills), then the rest.
    pub fn preamble(&self) -> String {
        let mut out = String::new();
        fn set(out: &mut String, n: u16) {
            out.push_str(&format!("\x1b[?{n}h"));
        }
        if self.alt_screen {
            set(&mut out, 1049);
        }
        match self.mouse {
            1 => set(&mut out, 1000),
            2 => set(&mut out, 1002),
            3 => set(&mut out, 1003),
            _ => {}
        }
        match self.encoding {
            1 => set(&mut out, 1005),
            2 => set(&mut out, 1006),
            _ => {}
        }
        // The emulator starts with 1007 on, so a program that turned it off is told so.
        out.push_str(if self.alternate_scroll {
            "\x1b[?1007h"
        } else {
            "\x1b[?1007l"
        });
        if self.focus {
            set(&mut out, 1004);
        }
        if self.paste {
            set(&mut out, 2004);
        }
        if self.cursor_keys {
            set(&mut out, 1);
        }
        out
    }

    fn text(&self, run: &[u8; 16]) -> String {
        let hex: String = run.iter().map(|b| format!("{b:02x}")).collect();
        format!(
            "{VERSION} {hex} {} {} {} {} {} {} {}\n",
            u8::from(self.alt_screen),
            self.mouse,
            self.encoding,
            u8::from(self.alternate_scroll),
            u8::from(self.focus),
            u8::from(self.paste),
            u8::from(self.cursor_keys),
        )
    }

    /// The modes a file's text names for `run`, or `None` for anything else: another run, another shape, a value outside the set.
    fn parse(text: &str, run: &[u8; 16]) -> Option<Self> {
        if text.len() > MAX_FILE {
            return None;
        }
        let mut words = text.strip_suffix('\n')?.split(' ');
        if words.next()? != VERSION {
            return None;
        }
        let hex: String = run.iter().map(|b| format!("{b:02x}")).collect();
        if words.next()? != hex {
            return None;
        }
        let mut number = |max: u8| -> Option<u8> {
            let word = words.next()?;
            if word.len() != 1 {
                return None;
            }
            let n = word.as_bytes()[0].checked_sub(b'0').filter(|n| *n <= max)?;
            Some(n)
        };
        let kept = Self {
            alt_screen: number(1)? == 1,
            mouse: number(3)?,
            encoding: number(2)?,
            alternate_scroll: number(1)? == 1,
            focus: number(1)? == 1,
            paste: number(1)? == 1,
            cursor_keys: number(1)? == 1,
        };
        words.next().is_none().then_some(kept)
    }
}

fn file_of(data: &Path, agent: &str) -> Option<PathBuf> {
    let safe = !agent.is_empty()
        && agent.len() <= 64
        && agent
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    safe.then(|| data.join(FOLDER).join(agent))
}

/// Writes the modes of `agent`'s run: the folder private (0700), the file whole beside itself and renamed over, never synced (a killed
/// or crashed node loses nothing it wrote; only a power loss could, and then the holder is gone too), so a write costs a fraction of
/// a millisecond. A node killed in the middle leaves the old file. Whether a quiet program takes its file away is the caller's:
/// [`forget`].
pub fn keep(data: &Path, agent: &str, run: &[u8; 16], kept: &Kept) -> std::io::Result<()> {
    let Some(file) = file_of(data, agent) else {
        return Ok(());
    };
    agora_platform::ensure_private_dir(&data.join(FOLDER))?;
    agora_platform::write_private_quick(&file, kept.text(run).as_bytes())
}

/// What the file of `agent` says about `run`; `None` for no file, another run, or anything that is not exactly ours.
pub fn read(data: &Path, agent: &str, run: &[u8; 16]) -> Option<Kept> {
    let file = file_of(data, agent)?;
    let mut text = Vec::new();
    use std::io::Read as _;
    std::fs::File::open(file)
        .ok()?
        .take(MAX_FILE as u64 + 1)
        .read_to_end(&mut text)
        .ok()?;
    Kept::parse(std::str::from_utf8(&text).ok()?, run)
}

/// Takes `agent`'s file away (its run ended).
pub fn forget(data: &Path, agent: &str) -> std::io::Result<()> {
    let Some(file) = file_of(data, agent) else {
        return Ok(());
    };
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Takes away every file of the folder whose name is not in `live` (an agent that ended while the node was down, a temporary a killed
/// write left). Only plain files; anything else is left alone.
pub fn sweep(data: &Path, live: &std::collections::BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(data.join(FOLDER)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let keep = name.to_str().is_some_and(|n| live.contains(n));
        if !keep && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-tmodes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn wrongstack() -> Kept {
        Kept {
            alt_screen: true,
            mouse: 2,
            encoding: 2,
            ..Kept::default()
        }
    }

    /// The modes a program that asked once at its start has, as the emulator reports them, are what a take-up gets back.
    #[test]
    fn modes_kept_for_a_run_come_back_for_that_run_only() {
        let d = dir("roundtrip");
        let run = [7u8; 16];
        keep(&d, "agent-9", &run, &wrongstack()).unwrap();
        assert_eq!(read(&d, "agent-9", &run), Some(wrongstack()));
        assert_eq!(read(&d, "agent-9", &[8u8; 16]), None, "another run");
        assert_eq!(read(&d, "agent-10", &run), None, "another agent");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Focus reporting alone is quiet where the PTY turns it on for every program (a Windows pseudo console) and kept elsewhere, where
    /// it is the program's own (t-12310); with another mode it is kept and replayed everywhere.
    #[test]
    fn focus_alone_is_kept_unless_the_pty_sets_it() {
        let focus = Kept {
            focus: true,
            ..Default::default()
        };
        assert!(!focus.is_quiet_where(false), "the program's own 1004");
        assert!(focus.is_quiet_where(true), "the pseudo console's 1004");
        assert_eq!(focus.is_quiet(), agora_platform::PTY_SETS_FOCUS_REPORTING);
        assert!(focus.preamble().contains("\x1b[?1004h"));
        for pty_sets_focus in [false, true] {
            assert!(Kept::default().is_quiet_where(pty_sets_focus));
            let with_mouse = Kept { mouse: 2, ..focus };
            assert!(!with_mouse.is_quiet_where(pty_sets_focus));
        }
        let with_mouse = Kept { mouse: 2, ..focus };
        assert!(with_mouse.preamble().contains("\x1b[?1004h"));
    }

    /// `forget` takes the file away (a program that went back to quiet, an agent that ended); a second one is not an error.
    #[test]
    fn forget_takes_the_file_away() {
        let d = dir("forget");
        let run = [1u8; 16];
        keep(&d, "agent-1", &run, &wrongstack()).unwrap();
        assert!(d.join(FOLDER).join("agent-1").exists());
        forget(&d, "agent-1").unwrap();
        assert_eq!(read(&d, "agent-1", &run), None, "reset before the kill");
        forget(&d, "agent-1").unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The sweep takes the files of agents that are not live and any leftover temporary; a live agent's stays.
    #[test]
    fn the_sweep_keeps_only_live_agents_files() {
        let d = dir("sweep");
        let run = [2u8; 16];
        keep(&d, "agent-1", &run, &wrongstack()).unwrap();
        keep(&d, "agent-2", &run, &wrongstack()).unwrap();
        std::fs::write(d.join(FOLDER).join("agent-1.new"), "x").unwrap();
        sweep(&d, &["agent-1".to_string()].into_iter().collect());
        assert!(read(&d, "agent-1", &run).is_some());
        assert!(read(&d, "agent-2", &run).is_none());
        assert!(!d.join(FOLDER).join("agent-1.new").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The folder is the node's own and private.
    #[cfg(unix)]
    #[test]
    fn the_folder_and_file_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("private");
        keep(&d, "agent-1", &[1u8; 16], &wrongstack()).unwrap();
        let mode = |p: PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(d.join(FOLDER)), 0o700);
        assert_eq!(mode(d.join(FOLDER).join("agent-1")), 0o600);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file that is not exactly ours is never read: another shape, a value outside the set, extra words, a long file, an unsafe name.
    #[test]
    fn a_file_that_is_not_ours_is_ignored() {
        let d = dir("foreign");
        let run = [3u8; 16];
        let hex: String = run.iter().map(|b| format!("{b:02x}")).collect();
        std::fs::create_dir_all(d.join(FOLDER)).unwrap();
        let put = |text: &str| std::fs::write(d.join(FOLDER).join("agent-3"), text).unwrap();
        put(&format!("v1 {hex} 1 2 2 0 0 0 0\n"));
        assert_eq!(read(&d, "agent-3", &run), Some(wrongstack()));
        for bad in [
            format!("v2 {hex} 1 2 2 0 0 0 0\n"),
            format!("v1 {hex} 1 4 2 0 0 0 0\n"),
            format!("v1 {hex} 1 2 3 0 0 0 0\n"),
            format!("v1 {hex} 2 2 2 0 0 0 0\n"),
            format!("v1 {hex} 1 2 2 0 0 0\n"),
            format!("v1 {hex} 1 2 2 0 0 0 0 0\n"),
            format!("v1 {hex} 1 2 2 0 0 0 0"),
            format!("v1 {hex} 1 22 2 0 0 0 0\n"),
            format!("v1 {hex} \x1b[?1049h 2 2 0 0 0 0\n"),
            format!("v1 {hex} 1 2 2 0 0 0 0\n{}", "x".repeat(200)),
        ] {
            put(&bad);
            assert_eq!(read(&d, "agent-3", &run), None, "{bad:?}");
        }
        assert_eq!(read(&d, "../agent-3", &run), None);
        assert!(keep(&d, "../x", &run, &wrongstack()).is_ok());
        assert!(!d.join("x").exists());
        assert!(!d.join(FOLDER).join("../x").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The preamble is the fixed table's, alternate screen first, and nothing else.
    #[test]
    fn the_preamble_is_the_tables_own() {
        assert_eq!(
            wrongstack().preamble(),
            "\x1b[?1049h\x1b[?1002h\x1b[?1006h\x1b[?1007l"
        );
        let all = Kept {
            alt_screen: true,
            mouse: 3,
            encoding: 1,
            alternate_scroll: true,
            focus: true,
            paste: true,
            cursor_keys: true,
        };
        assert_eq!(
            all.preamble(),
            "\x1b[?1049h\x1b[?1003h\x1b[?1005h\x1b[?1007h\x1b[?1004h\x1b[?2004h\x1b[?1h"
        );
        assert_eq!(Kept::default().preamble(), "\x1b[?1007l");
    }

    /// What the emulator reports after a program asked once, then a lot of output, is what is kept; fed to a blank emulator the
    /// preamble gives it the same flags (the take-up's side).
    #[test]
    fn the_preamble_restores_what_the_emulator_reported() {
        use agora_vt::{AlacrittyTerminal, Size, Terminal};
        let size = Size { cols: 80, rows: 24 };
        let mut live = AlacrittyTerminal::with_scrollback(size, 100);
        live.feed(b"\x1b[?1049h\x1b[?1000h\x1b[?1002h\x1b[?1006h");
        live.feed(&vec![b'x'; 2 << 20]);
        let kept = Kept::of(&live.modes());
        // The emulator starts with 1007 on and the program never touched it.
        assert_eq!(
            kept,
            Kept {
                alternate_scroll: true,
                ..wrongstack()
            }
        );
        let mut next = AlacrittyTerminal::with_scrollback(size, 100);
        next.feed(kept.preamble().as_bytes());
        let (a, b) = (live.modes(), next.modes());
        assert_eq!(
            (a.alt_screen, a.mouse_tracking, a.mouse_encoding),
            (b.alt_screen, b.mouse_tracking, b.mouse_encoding)
        );
        assert_eq!(Kept::of(&b), kept);
    }

    /// The cost the supervision tick adds (AGENTS.md: measured, not argued): `modes()` + `Kept::of` on a terminal that has seen a lot of
    /// output, and a write of 50 terminals' files at once (each toggling mouse and paste). Run with `--ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn the_cost_of_a_tick() {
        use agora_vt::{AlacrittyTerminal, Size, Terminal};
        let mut live = AlacrittyTerminal::with_scrollback(Size { cols: 80, rows: 24 }, 1000);
        live.feed(b"\x1b[?1049h\x1b[?1002h\x1b[?1006h");
        live.feed(&vec![b'x'; 4 << 20]);
        let n = 100_000;
        let t = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(Kept::of(&live.modes()));
        }
        println!("modes() + Kept::of: {:?} each", t.elapsed() / n);
        let d = dir("cost");
        let kept = wrongstack();
        let t = std::time::Instant::now();
        for i in 0..50 {
            keep(&d, &format!("agent-{i}"), &[i as u8; 16], &kept).unwrap();
        }
        println!("50 terminals' files written: {:?} in all", t.elapsed());
        let _ = std::fs::remove_dir_all(&d);
    }
}
