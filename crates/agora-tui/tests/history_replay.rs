//! ADR-0100 decisions 2 and 4: the terminal client's pane, fed what the node sends a subscription that asks for history (kind 4
//! frames, the kind 1 repaint, the kind 2 size) from a probe program on a real pseudo-terminal, holds exactly the node's history in
//! its scrollback (what the wheel reads); a later resize keeps it the node's, and a repaint fed again at its size never copies the
//! screen into it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agora_node::terminal::{Output, OutputSubscription, TerminalHandle, TerminalOptions};
use agora_platform::{spawn, PtyConfig};
use agora_tui::preview::{PaneFeed, HISTORY_LINES};
use agora_vt::{Size, Terminal};

const SIZE: Size = Size { cols: 60, rows: 10 };

/// The scrollback's lines as text, oldest first.
fn history(t: &dyn Terminal) -> Vec<String> {
    (1..=t.history_len())
        .rev()
        .map(|back| {
            let mut line = String::new();
            for col in 0..t.size().cols {
                match t.history_cell(back, col) {
                    Some(c) if !c.spacer => line.push(c.ch),
                    Some(_) => {}
                    None => break,
                }
            }
            line.trim_end().to_string()
        })
        .collect()
}

fn screen(t: &dyn Terminal) -> Vec<String> {
    (0..t.size().rows)
        .map(|r| t.line(r).trim_end().to_string())
        .collect()
}

/// A probe that prints 300 numbered lines, then waits, redrawing its screen on every resize.
fn probe() -> TerminalHandle {
    probe_running(concat!(
        // On a resize it clears and redraws its screen, as the console host (ConPTY) does on Windows. It polls its size rather than
        // trapping WINCH, as the probe below does: on Windows, Git's sh can lose a WINCH that comes while it starts `sleep`.
        "last=$(stty size); ",
        "i=1; while [ $i -le 300 ]; do echo \"history line $i\"; i=$((i+1)); done; printf 'probe ready'; ",
        "while :; do s=$(stty size); if [ \"$s\" != \"$last\" ]; then last=$s; printf \"\\033[H\\033[2Jprobe redrawn\"; fi; ",
        "sleep 0.1; done",
    ))
}

/// `script` run by `sh` on a pseudo-terminal of [`SIZE`], once it has written `probe ready`.
fn probe_running(script: &str) -> TerminalHandle {
    let mut cfg = PtyConfig::new(vec!["sh".into(), "-c".into(), script.into()]);
    cfg.cols = SIZE.cols;
    cfg.rows = SIZE.rows;
    let opts = TerminalOptions {
        size: SIZE,
        ..TerminalOptions::default()
    };
    let h = TerminalHandle::start(spawn(&cfg).expect("spawn"), opts).expect("start");
    let end = Instant::now() + Duration::from_secs(20);
    let mut seq = 0;
    loop {
        let s = h.wait_change(seq, Duration::from_millis(100));
        if s.lines.iter().any(|l| l.contains("probe ready")) {
            break;
        }
        assert!(
            Instant::now() < end,
            "the probe never got ready: {:?}",
            s.lines
        );
        seq = s.seq;
    }
    h
}

/// Feeds the pane what the node sends after the screen, as `Preview::pump` does, until the node has been quiet for a moment: output,
/// and sizes (a size after output asks for a fresh screen, which the pane takes with the history it asks for, none once it has its
/// own). The node's own reaction to a resize reaches the pane this way too: on Windows the console host (ConPTY) repaints its screen
/// after a resize, which changes what the node's emulator holds (Windows CI, #964), and the pane gets the same bytes.
fn follow(h: &TerminalHandle, sub: &mut OutputSubscription, feed: &mut PaneFeed) {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        match sub.recv_timeout(Duration::from_millis(500)) {
            Ok(Output::Data(b)) => feed.data(&b),
            Ok(Output::Resize(size)) => {
                if feed.resized(size.cols, size.rows) {
                    let (frames, snap, next) =
                        h.subscribe_with_history(feed.history_to_ask() as usize);
                    feed.screen(snap.to_ansi(), frames.concat());
                    assert!(!feed.resized(snap.size.cols, snap.size.rows));
                    *sub = next;
                }
            }
            Ok(other) => panic!("unexpected {other:?}"),
            Err(_) => return,
        }
    }
    panic!("the node never went quiet");
}

/// [`follow`] as `Preview::pump` does where the machine takes a repaint on the stream (ADR-0100 Amendment A): a size after output asks
/// for a fresh screen on the same subscription, which comes behind everything the stream already held and is fed with no history.
/// Returns the last screen it fed.
fn follow_in_band(
    sub: &OutputSubscription,
    feed: &mut PaneFeed,
) -> Option<agora_node::terminal::Snapshot> {
    let asker = sub.repainter();
    let mut last = None;
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        match sub.recv_timeout(Duration::from_millis(500)) {
            Ok(Output::Data(b)) => feed.data(&b),
            Ok(Output::Resize(size)) => {
                if feed.resized(size.cols, size.rows) {
                    assert!(asker.request());
                }
            }
            Ok(Output::Repaint(c)) => {
                let snap = c.into_snapshot();
                feed.screen(snap.to_ansi(), Vec::new());
                last = Some(snap);
            }
            Ok(other) => panic!("unexpected {other:?}"),
            Err(_) => return last,
        }
    }
    panic!("the node never went quiet");
}

/// Whether `sh` (the probe) can be found on `PATH`, as in `crates/agora/tests/cli.rs`. Every Unix has it; on Windows it comes with
/// Git's `usr\bin`, which CI runners put on `PATH` and a default Git for Windows install does not (#972).
fn sh_on_path() -> bool {
    std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| d.join("sh").is_file() || d.join("sh.exe").is_file())
    })
}

#[test]
fn a_fresh_pane_holds_the_replayed_history_and_a_resize_refeed_does_not_repeat_it() {
    if !sh_on_path() {
        eprintln!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
        return;
    }
    let h = probe();
    let feed_from = |lines: usize| {
        let (frames, snap, sub) = h.subscribe_with_history(lines);
        let mut feed = PaneFeed::new();
        feed.screen(snap.to_ansi(), frames.concat());
        assert!(!feed.resized(snap.size.cols, snap.size.rows));
        (feed, snap, sub)
    };
    let kept = h.inspect(history);
    assert!(
        kept.len() >= 290,
        "the node keeps the output: {}",
        kept.len()
    );
    // The numbered lines are all there, in order. ConPTY (Windows) may leave blank rows before them, so the fixture skips leading
    // blank rows here (Codex, #964); the replay below is compared with the node's history exactly, blank rows included.
    let numbered: Vec<&str> = kept
        .iter()
        .map(String::as_str)
        .skip_while(|l| l.is_empty())
        .take(300)
        .collect();
    let want: Vec<String> = (1..=numbered.len())
        .map(|i| format!("history line {i}"))
        .collect();
    assert!(numbered.len() >= 290, "the numbered lines: {numbered:?}");
    assert_eq!(
        numbered,
        want.iter().map(String::as_str).collect::<Vec<_>>()
    );

    // A fresh pane asks for its own scrollback, and gets every line the node keeps, in order, with the screen drawn over them.
    let fresh = PaneFeed::new();
    assert_eq!(fresh.history_to_ask(), HISTORY_LINES);
    let (mut feed, snap, mut sub) = feed_from(HISTORY_LINES as usize);
    assert_eq!(
        history(feed.screen_term()),
        kept,
        "the pane's scrollback is the node's"
    );
    assert_eq!(screen(feed.screen_term()), screen_of(&snap));
    // Once it shows a screen it keeps its own history: watching again asks for none.
    assert_eq!(feed.history_to_ask(), 0);

    // A later size (another window resized the terminal) only resizes the pane's emulator, as the node's own (#977): the history
    // stays the node's, never replayed again. A taller terminal pulls lines out of the history onto the screen in both. The pane
    // follows the node's stream, as the client does, so whatever the node's terminal writes after a resize reaches both.
    for size in [Size { cols: 60, rows: 14 }, Size { cols: 60, rows: 7 }] {
        h.resize(size).unwrap();
        follow(&h, &mut sub, &mut feed);
        assert_eq!(
            history(feed.screen_term()),
            h.inspect(history),
            "after a resize to {size:?}"
        );
    }
    // A fresh screen without history (watching again) and its own size: the screen is fed, then fed again at its size, and neither
    // copies it into the history (the pane clears its screen first without moving it there).
    let kept = h.inspect(history);
    let (frames, snap, _sub) = h.subscribe_with_history(0);
    assert!(frames.is_empty());
    feed.screen(snap.to_ansi(), Vec::new());
    assert!(!feed.resized(snap.size.cols, snap.size.rows));
    assert_eq!(
        history(feed.screen_term()),
        kept,
        "after a repaint and its size"
    );
    assert_eq!(screen(feed.screen_term()), screen_of(&snap));
    h.kill().unwrap();
}

/// The same when the program writes nothing on a resize: a size the pane had not yet read reaches it. After output since its screen
/// the pane reads one size, the node takes a second, smaller one (which moves the screen's top rows into its history), and the pane
/// asks for a fresh screen on the same stream (ADR-0100 Amendment A). Watching again instead dropped the second size with the old
/// stream: the pane's emulator never shrank to it, so the rows the node moved into its history never reached the pane's.
#[test]
fn a_size_the_pane_had_not_read_before_it_asks_for_a_screen_reaches_the_panes_history() {
    if !sh_on_path() {
        eprintln!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
        return;
    }
    let h = probe_running(concat!(
        // No trap: the program writes nothing on a resize, only an echo of each line it reads. A read a resize interrupts fails
        // (Git's sh on Windows), so the loop goes on past a failed read instead of ending with it.
        "i=1; while [ $i -le 30 ]; do echo \"history line $i\"; i=$((i+1)); done; echo 'probe ready'; ",
        "while :; do if read l; then echo \"got $l\"; fi; done",
    ));
    let (frames, snap, sub) = h.subscribe_with_history(HISTORY_LINES as usize);
    let mut feed = PaneFeed::new();
    feed.screen(snap.to_ansi(), frames.concat());
    assert!(!feed.resized(snap.size.cols, snap.size.rows));
    // Output since the screen, read by the pane.
    h.send_input(b"x\n".to_vec()).unwrap();
    node_shows(&h, "got x");
    follow_in_band(&sub, &mut feed);
    h.resize(Size { cols: 60, rows: 8 }).unwrap();
    match sub.recv_timeout(Duration::from_secs(5)) {
        Ok(Output::Resize(size)) => assert!(
            feed.resized(size.cols, size.rows),
            "output came since the screen"
        ),
        other => panic!("expected the first size, got {other:?}"),
    }
    // The node takes the second size (`resize` applies it under the terminal's lock before it returns); the pane has not read it.
    h.resize(Size { cols: 60, rows: 5 }).unwrap();
    assert!(sub.repainter().request());
    let snap = follow_in_band(&sub, &mut feed).expect("the screen asked for");
    assert_eq!(screen(feed.screen_term()), screen_of(&snap));
    assert_eq!(
        history(feed.screen_term()),
        h.inspect(history),
        "the pane's history is the node's after its fresh screen"
    );
    h.kill().unwrap();
}

fn screen_of(snap: &agora_node::terminal::Snapshot) -> Vec<String> {
    let mut lines: Vec<String> = snap
        .lines
        .iter()
        .map(|l| l.trim_end().to_string())
        .collect();
    lines.resize(usize::from(snap.size.rows), String::new());
    lines
}

/// Waits until the node's own screen shows `text`: what the node has applied, whatever any subscription has read of it.
fn node_shows(h: &TerminalHandle, text: &str) {
    let end = Instant::now() + Duration::from_secs(10);
    let mut seq = 0;
    loop {
        let s = h.wait_change(seq, Duration::from_millis(100));
        if s.lines.iter().any(|l| l.contains(text)) {
            return;
        }
        assert!(
            Instant::now() < end,
            "the node never showed {text:?}: {:?}",
            s.lines
        );
        seq = s.seq;
    }
}

/// ADR-0100 Amendment A (t-4606), with the order driven rather than timed. After output since its screen, a size makes the pane ask
/// for a fresh screen. The program's clear after that resize (ED 2, which moves the old screen into the node's history) has reached
/// the node before the pane asks, and the pane has not yet read it. Asked for on the same stream, the screen comes behind the clear,
/// so the pane's history gets the rows the node moved there. Watching again instead (a new stream) dropped the clear with the old
/// one, the order the timed repro hit (macOS 5 of 36, Linux twice).
#[test]
fn a_clear_the_node_applied_before_the_pane_asks_for_a_screen_reaches_the_panes_history() {
    if !sh_on_path() {
        eprintln!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
        return;
    }
    let h = probe_running(concat!(
        // Numbered redraws, so the test can tell at the node which resize's clear it has applied. The probe polls its size instead
        // of trapping WINCH: on Windows, Git's sh lost a WINCH that came while it started `sleep` (about 1 run in 15), and a
        // poll misses none.
        "n=0; last=$(stty size); ",
        "i=1; while [ $i -le 30 ]; do echo \"history line $i\"; i=$((i+1)); done; printf 'probe ready'; ",
        "while :; do s=$(stty size); if [ \"$s\" != \"$last\" ]; then last=$s; n=$((n+1)); ",
        "printf \"\\033[H\\033[2Jprobe redrawn %d\" $n; fi; sleep 0.1; done",
    ));
    let (frames, snap, sub) = h.subscribe_with_history(HISTORY_LINES as usize);
    let mut feed = PaneFeed::new();
    feed.screen(snap.to_ansi(), frames.concat());
    assert!(!feed.resized(snap.size.cols, snap.size.rows));
    assert_eq!(history(feed.screen_term()), h.inspect(history));

    // The first resize: the pane reads its size and the redraw after it, so output has come since its screen.
    h.resize(Size { cols: 60, rows: 12 }).unwrap();
    node_shows(&h, "probe redrawn 1");
    follow_in_band(&sub, &mut feed);
    assert_eq!(
        history(feed.screen_term()),
        h.inspect(history),
        "after the first resize the pane holds the node's history"
    );

    // The second resize: the node applies the clear and redraw that follow it before the pane reads anything more.
    h.resize(Size { cols: 60, rows: 8 }).unwrap();
    node_shows(&h, "probe redrawn 2");
    // The pane now reads the stream up to the size and asks for a fresh screen, as `Preview::pump` does: the clear is still in the
    // stream, ahead of the screen.
    loop {
        match sub.recv_timeout(Duration::from_secs(5)) {
            Ok(Output::Data(b)) => feed.data(&b),
            Ok(Output::Resize(size)) => {
                assert!(
                    feed.resized(size.cols, size.rows),
                    "output came since the screen"
                );
                break;
            }
            Ok(other) => panic!("unexpected {other:?}"),
            Err(e) => panic!("the size never came: {e:?}"),
        }
    }
    assert!(sub.repainter().request());
    let snap = follow_in_band(&sub, &mut feed).expect("the screen asked for");
    assert_eq!(screen(feed.screen_term()), screen_of(&snap));
    assert_eq!(
        history(feed.screen_term()),
        h.inspect(history),
        "the pane's history is the node's after its fresh screen"
    );
    h.kill().unwrap();
}

/// t-5171 (ADR-0100 Amendment A): a line the program wrote past the right edge reaches the pane's screen through the repaint as one
/// line, so when the node's terminal is made wider or narrower the pane rewraps it as the node does. The repaint drew each row at its
/// own position before, so the pane kept the node's three rows as three lines (the shell case the amendment measured).
#[test]
fn a_line_wrapped_over_the_screens_rows_rewraps_in_the_pane_as_on_the_node() {
    if !sh_on_path() {
        eprintln!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
        return;
    }
    let h = probe_running(concat!(
        // No trap: the program writes nothing on a resize. One line of 150 characters, three rows at 60 columns.
        "i=0; l=''; while [ $i -lt 15 ]; do l=\"${l}wrapped$i..\"; i=$((i+1)); done; ",
        "printf '%s\\n' \"$l\" | cut -c1-150; printf 'probe ready'; ",
        "while :; do sleep 0.1; done",
    ));
    let (frames, snap, mut sub) = h.subscribe_with_history(0);
    assert!(frames.is_empty());
    let mut feed = PaneFeed::new();
    feed.screen(snap.to_ansi(), Vec::new());
    assert!(!feed.resized(snap.size.cols, snap.size.rows));
    assert_eq!(screen(feed.screen_term()), screen_of(&snap));
    assert!(
        snap.lines.iter().filter(|l| l.contains("wrapped")).count() == 3,
        "the line wraps over three rows: {:?}",
        snap.lines
    );
    for size in [
        Size { cols: 90, rows: 10 },
        Size { cols: 45, rows: 10 },
        Size {
            cols: 200,
            rows: 10,
        },
    ] {
        h.resize(size).unwrap();
        follow(&h, &mut sub, &mut feed);
        assert_eq!(
            screen(feed.screen_term()),
            h.inspect(screen),
            "the pane's screen is the node's at {size:?}"
        );
        assert_eq!(
            history(feed.screen_term()),
            h.inspect(history),
            "and so is its history at {size:?}"
        );
    }
    h.kill().unwrap();
}
