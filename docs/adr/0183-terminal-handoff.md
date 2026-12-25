# ADR-0183: Transfer terminal state at a clean holder handoff

Status: Accepted
Date: 2026-12-14

## Context

Issue #1287 extends the quiet-screen case of ADR-0079 decision 4 to mouse tracking. The current private holder link only returns buffered output.

## Decision

Negotiate a private holder-link extension. Mark a byte boundary per held run, drain up to it, and buffer subsequent bytes in the holder. Transfer a bounded, versioned VT snapshot in chunks, with run identity, dimensions, boundary, length and integrity check. Include both screens, cursor, scroll region, styles, modes and pending parser state. Acknowledge only a complete snapshot. Restore before replaying the suffix exactly once. Discard on release or a different run.
Keep the existing redraw path on old holders, timeout, overflow, crash, mismatch or decoding failure. No terminal bytes go to the hub or event store.

## Consequences and checks

Requires a backend snapshot interface and private frame fixtures. Measure shutdown time and peak memory with 50 panes. Test split escapes, resize, quiet shells, alternate screen and mouse reports across clean restarts on Unix and Windows.

## Build note: a node that ends without a handoff (t-12031)

The snapshot above exists only for a clean end. A node that is killed or crashes leaves the holder's buffered bytes alone, and a full-screen
program that asked for the alternate screen and for mouse reports once, at its start (WrongStack's terminal UI does), has none of them in
the next node's emulator: the wheel then scrolls the window's own history instead of the program.

- **A file, not a tracker.** The node's emulator already follows every byte. Each supervision tick (amended by
  [ADR-0201](0201-save-changed-terminal-modes-on-the-next-tick.md): once a second before, and still at most one write a second for each
  terminal) reads its modes (a lock held for about 65 ns for each held terminal; nothing on the PTY path, no new parser, no holder-link
  change) and, when the
  closed set below changed, writes `<data>/terminal-modes/<agent>` (the folder 0700, the file 0600, written beside itself and renamed over,
  not synced: a killed or crashed node loses nothing it wrote, and a power loss takes the holder too). At most 8 files are written a tick
  (50 files take about 5 ms in a debug build, so a tick's share is under a millisecond). The set: the alternate screen (1049), mouse
  reports (1000, 1002, 1003), their encoding (1005, 1006), 1007, 1004, 2004 and DECCKM. A file is taken away when its terminal is gone,
  or when this node saw that run with modes and then without; a terminal this node first sees quiet leaves an old file alone (a take-up
  that could not use it keeps it for a second unclean end). A minute after the first tick, files of agents that are not held terminals
  (ended while the node was down, a leftover temporary) are swept.
- **At a take-up with no snapshot** the file is read if its run is the held process's run (its birth identity, so another run's file is
  never used), accepted only as exactly the shape above (numbers from that set, at most 128 bytes), and turned into bytes from a fixed table
  (the alternate screen first: `?1049h` on a blank emulator saves the cursor and shows an empty screen, which the holder's bytes after it
  fill; a program that sets 1049 again in those bytes changes nothing; then the rest, with 1007 always said, as the emulator starts with
  it on). A program's bytes are never kept or replayed through it, and a program can set these modes itself, so it is no new
  capability. What the program changed since the last write (within a tick, or within a second of an earlier write) is in the holder's
  bytes, which come after, unless the holder's ring wrapped past it (more output than the ring holds in that time). A program that turned only 1007 off is not kept (a shell at
  its prompt leaves no file), nor, on Windows, one that set only 1004: a Windows pseudo console turns focus reporting on for every
  program at its start, so counted alone no held terminal there would be quiet, and a take-up's emulator that saw only that would write
  over the file it needs. With another mode it is kept and replayed. On Linux and macOS nothing stands between the program and the node,
  so a 1004 the node sees is the program's own and is kept alone too (t-12310).
- **A snapshot that did arrive wins**: the file is not fed on top of it.
- **Measured** (debug build, Apple M-series): `modes()` plus the closed set 65 ns; 50 terminals' files at once 5.3 ms.

## Note (2026-12-22, t-13437): past the budget the screen itself is handed over, and the nudge has a gap

The recording holds what a program wrote since its start, so every agent that runs for long is past the budget, and so is one whose
window changed its size more than 64 times. Such an agent came back from every restart and update of its node with a blank screen. The
redraw path did not help an idle one: the two resizes of the nudge followed each other at once, the program read its size after both,
found the size it already had and drew nothing (Codex 0.179 in a sandbox: 60 bytes, against 2,784, its whole screen, with 20 ms
between them). A blank screen matches no rule, so mail was not typed either.

- **At a clean stop** without a recording the node writes a new one: the newest scrollback lines (at most 512 KiB, none on the
  alternate screen) and the screen as a window is given it (ADR-0100: text, styles, modes, scroll region, cursor, pen). Same `VT01`
  form, same holder message, still in the holder's memory only. Not carried: the main screen under an alternate one, and the start of an
  escape sequence cut by the stop. This is done by the node that ends, so it helps from the update after the one that brings it.
- **At a take-up with no recording, or with one whose screen is blank,** the terminal is one row shorter for 250 ms, then until its program writes something, at most 1 s; then it gets
  the size it has at that time (a window may have changed it). A node that stops in between gives it back first. This is done by the
  node that starts, so it also brings back a screen that was already lost, and one lost to a killed node (ADR-0079 decision 4), for
  every program that draws when its size changes. A quiet shell does not. A screen that came over whole gets the two sizes at once, as
  before: its program has nothing to draw again, and Claude Code would print its conversation a second time.
