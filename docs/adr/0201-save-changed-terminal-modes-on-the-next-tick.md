# 0201. Save changed terminal modes on the next tick
Status: Proposed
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
