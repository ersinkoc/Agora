# 0201. Save changed terminal modes on the next tick
Status: Accepted 2026-12-25 (the maintainer, relayed by agent-305), built the same day (t-15495).
Date: 2026-12-22
Task: t-13213

## Context

If a node dies just after a program starts, the program can stay alive but stop receiving focus or mouse
reports after reconnection. The node may have read the request and died before saving it. In 20 macOS runs
of the W6 focus check with and without the wheel patch on d206f6d7a, focus reports resumed in all 17 runs with a saved mode and in none of
the three without it. Sampling the first output after a pause can miss the request too. The shell can echo
the command before the program runs.

## Decision

Amend only the read interval in the [ADR-0183 build note](0183-terminal-handoff.md) (Amendment A).
On each existing supervision tick (normally 100 ms), read the modes of held terminals eligible for a write.
Save a changed value on that tick. After a successful write or removal, wait one second before sampling that
terminal again, then keep the latest value if it changed. Keep the eight-write limit per tick and retry
deferred changes on later ticks. Preserve run identity checks and the rules for quiet terminals.
The parser, PTY path, file format and protocol stay unchanged.

## Consequences

At ADR-0183's 65 ns per sample, 40 idle terminals at ten ticks a second cost an estimated 26 µs per second
for sampling alone. Measure the full pass and idle CPU before shipping. Test crashes before and after the
first save separately, rapid changes within one second and more than eight simultaneous changes.
A crash can still beat the next tick or a deferred write. Earlier screen contents remain subject to
[ADR-0079](0079-a-terminal-holder-keeps-agents-alive-when-the-node-stops.md).

## Build note (2026-12-25, t-15495)

Built as decided. A save that failed also waits its second, so a full disk is not asked ten times a second. A terminal that turns quiet
again without ever having been seen otherwise costs no write and no wait. However fast a program changes its modes, its terminal is
written once a second at most, so 40 terminals that never stop changing cost 40 writes a second (about 5 ms) where it was eight; the
eight a tick allow 80. The lock the terminal's reader needs is held only to copy the flags; the file is written after it is given back.

Measured on macOS (10 cores, release build) before the change:

- One pass over 40 held terminals with nothing to write: median 3.0 µs, p99 3.4 µs (5 runs of 20,000), so ten a second cost about 30 µs.
  A pass that writes eight files: median 0.9 ms, longest 1.4 ms.
- A node with 40 idle held terminals, one look a second against every tick, in turns inside one process (12 windows of 20 s each): 1.37 %
  against 1.38 % of one core, with a spread of 1.21 to 1.46 % in both. The node's own idle use stays above the budget at 40 terminals
  (F517980); this change adds nothing that can be seen.
