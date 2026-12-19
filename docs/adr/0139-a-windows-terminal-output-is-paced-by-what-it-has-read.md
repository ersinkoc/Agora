# 0139. A window's terminal output is paced by what it has read
Status: Accepted
Date: 2026-11-30
Accepted: 2026-11-30 (the maintainer, in the merger chat: "evet", answering the recommendation list that proposed option 1, window
credits, with its schema addition). Option 1 is the decision; options 2 and 3 are not built. The open questions' answers are the
build's to propose: a fixed budget (256 KiB) over every relayed frame, terminal and chat (one count; a chat snapshot is a relayed frame
too).

## Context

ADR-0022 makes "input beats output" a requirement, and ADR-0029 says a client that falls behind is not waited for: the hub drops
output for it and it gets a fresh snapshot. The measurement of many panes in a real browser (`docs/design/performance.md`, "Many
panes in a real browser", `scripts/perf-panes.mjs`, 2026-11-30) found the requirement missed in one common case: with five panes of
one window flooding output, a key's echo in a sixth pane is drawn after p95 358–411 ms (35 ms with the others quiet). Drawing keeps
up (no long task, frames at 60 Hz); the echo waits in line behind the other panes' bytes.

Where it waits, measured:
- Not in the node, not in the browser's main thread, and not when the floods go to another window (p95 38 ms). It is per window.
- The hub's per-window relay queue was one FIFO of 512 frames across all the window's terminals. It is now fair per terminal (a
  frame of each waiting terminal in turn, and the terminal furthest behind is the one let go: `router.rs` `ClientQueue`, commit with
  this ADR's follow-up). That ended the lost echoes (a quiet pane's relay was closed when the shared queue overflowed) but not the
  wait: `crates/agora-hub/tests/flood_latency.rs` `a_keys_echo_while_five_other_panes_of_the_window_flood` (a window reading 10 MB/s,
  loopback) still has p95 ~500 ms.
- The rest is bytes the hub has already handed to the socket: its own send buffer and the window's receive buffer, which the kernels
  grow to megabytes on a fast link. Reordering in the hub cannot reach them. One experiment capping the hub's unsent bytes
  (`TCP_NOTSENT_LOWAT` 16 KiB) brought p95 to 181 ms in the same test; the receive side was left.

So the hub must keep most of a window's backlog itself, where it is fair, and put on the wire only about what the window can take
soon. That needs to know how much the window has read.

## Options

1. **Window credits (schema).** A window that announces the capability `relay.credits` sends, on stream 0 or each dynamic stream, a
   small frame "I have read N more bytes" (a new frame kind, defined in `schema/`). The hub keeps at most a window budget (for example
   256 KiB) of terminal bytes in flight to that window, unacknowledged, and serves the rest from its fair queue. A window without the
   capability is served as today. End to end, also through a proxy or `tailscale serve`, and the window decides what "read" means (a
   browser can credit after the terminal has taken the bytes, so a page that cannot draw falls behind and is given a snapshot instead
   of a backlog). Cost: a schema addition, the window side in `apps/web` and `agora-tui`, golden fixtures.
2. **Cap the hub's unsent bytes (no schema).** `TCP_NOTSENT_LOWAT` on the hub's accepted sockets (Linux and macOS; Windows has no
   equivalent). Needs a new dependency edge `agora-hub` → `agora-platform` (socket options are platform code). Partial: it bounds the
   hub's side only; the window's receive buffer stays, and behind a reverse proxy or `tailscale serve` it bounds only the hop to the
   proxy.
3. **WebSocket ping as the read signal (no schema).** The hub times a WebSocket ping to the window and stops sending terminal bytes
   while the round trip is long. Whether a browser's pong waits for the page to consume what came before the ping (Chromium reads a
   WebSocket only as the page takes its messages, so it may) is not known; one `perf-panes` experiment would settle it. Neither the
   terminal client nor a proxy is covered by it either.

## Decision

Option 1. The fair queue stays: it decides what goes next when the window has room.

## Consequences

- With option 1 a window's echo waits at most the budget at its read rate (256 KiB at 10 MB/s is about 25 ms), not the kernels'
  buffers; a flooding pane that the window cannot draw falls behind on the hub and is given a fresh snapshot (ADR-0029 as today).
- A new capability, frame kind and fixtures; the web window and the terminal client credit what their terminal emulator has taken.
- Option 2 alone adds a crate dependency edge and helps only on Linux and macOS, directly connected.
- A window whose terminal never takes its output (a view that is gone or never parses) pays for it only after 500 ms, so such a window
  gets about 256 KiB per 500 ms; a pane that catches up does so at that rate, or through the snapshot after its relay is let go.

## Open questions

1. The budget: fixed (256 KiB) or from the measured round trip?
2. Does a chat relay (ADR-0090) take part in the budget, or only terminals?

## Status of the build

Built 2026-11-30 (t-322): the schema (`Subscribe.relay_credits`, `RelayCredit` on control stream 0 kind 7, golden fixtures in
`schema/fixtures/relay-credits/`), the hub (`server/client.rs`: a paced window has at most `RELAY_BUDGET` = 256 KiB of relayed payload
in flight; a credit never raises it above the budget; a closed stream's waiting frames go with its close, `router.rs` `take_closed`),
the web window (`net/live.ts`: pays for a terminal's output once xterm has taken it, `done` on the `data` event, at the latest after 500
ms; for anything else when it arrives; at least every 32 KiB and within 20 ms. Paying on arrival only reached p95 300 ms in the browser:
the backlog moved into xterm's write buffers) and the terminal client
(`client.rs` `Link`: counts what it reads and pays at 32 KiB before its next wait, never inside one a timeout may cut; what it owes
below that is at most 32 KiB of the budget, so the hub never stops for it). Bench: `crates/agora-hub/tests/flood_latency.rs`
`a_keys_echo_while_five_other_panes_of_the_window_flood`, a window reading 10 MB/s: echo p95 501 ms unpaced, 27 ms paying credits
(30 MB/s: 187 and 17 ms); `a_paced_window_is_sent_no_more_than_its_credit` holds the bound, the resumption on a credit and the cap.
Real browser (`scripts/perf-panes.mjs`, headless Chromium, five panes flooding the same window): p95 358–411 ms before, 94 ms after.

## Amendment A. A key's echo may pass the credit right after the key (t-10990)

Status: Accepted 2026-12-19 (the maintainer, about 10:55, relayed by agent-224: "ADR-0139 evet"; as written, the three questions as
recommended: the measurement first, the values fixed for the first build)
Date: 2026-12-19
Task: t-10990

Proposed by gmktec-ubuntu/agent-59 for the project leader (agent-224), from t-10970's traces (`docs/design/performance.md`, "What
the window's main thread does while other panes flood"). It changes this ADR's one bound, "at most `RELAY_BUDGET` of relayed payload in
flight to a paced window", so it needed the maintainer's word (given, see Status). **No `schema/` or protocol change**: the window pays as today; only the hub
decides what it may send. It is built in the order of question 2's answer: the measurement first.

**Why.** With three other panes of the window flooding (headless Chrome on gmktec, `perf-panes.mjs 32`, `PERF_SPLIT`, four runs), a key's
echo takes p50 2 to 6 ms and p95 25 to 60 ms from leaving the page to coming back (out → back), against 1 to 4 ms quiet. The page pays
for a terminal's output only once xterm has parsed it (the decision above, to keep the backlog on the hub where it is fair), and xterm
parses in slices between draws, so the window's 256 KiB is often spent: the echo's frame then waits in the fair queue until a credit
comes, although it is a few bytes and the person is waiting for it. The rest of out → back is the bytes already in flight ahead of it
(at most the budget), which no reordering on the hub can pass, and the page taking its WebSocket messages in turn.

**Not yet known: how much of out → back is the wait for room.** The traces time the page's side only. So the first step is to measure,
not to build: a temporary hub build that notes, for each frame of the typed terminal, when the router queued it, when the relay pass sent
it and the room at that moment, under `perf-panes.mjs 32` with `PERF_SPLIT` (the page notes when it arrived). If the wait for room is
most of the 25 to 60 ms, the change below is worth building; if the bytes in flight are, it is not, and option 2 below (a smaller budget
while a window types) is the lever instead. The measurement and its numbers are added here before the maintainer decides.

**Measured (t-10990, 2026-12-19, gmktec).** A temporary release build of 675d8f181, never pushed, wrote one line per relayed frame:
when the router queued it, when the relay pass sent it, and how much of that wait the window had no room. `perf-panes.mjs 32` with
`PERF_SPLIT`, headless Chrome, six panes with five flooding (load 8 to 18). Each of 55 of 60 keys per run was matched to its own echo
frame (1 byte) by wall clock, and out → back was cut into three parts. Two runs:

| Part of out → back | p50 | p95 |
| --- | --- | --- |
| out → back (the page) | 47 to 70 ms | 119 to 127 ms |
| out → the echo queued for the window on the hub (page, hub, node, the agent's echo, back to the router) | 8 to 12 ms | 46 ms |
| queued → sent by the hub (of it, the window had no room) | 0.5 to 7.5 ms (0 to 7.4) | 29 to 34 ms (29 to 34) |
| sent by the hub → back in the page (the bytes ahead of it, the page taking its messages in turn) | 32 to 41 ms | 56 to 82 ms |

The wait for room is **16 to 17 % of out → back** on average, never most of it. The largest part comes after the hub has sent the echo.
The command's answer to the same key shows this too: it is never paced and is a few bytes, yet it takes p50 30 to 39 ms and p95 80 to 120 ms
to come back on the same socket. Two earlier runs of the same build, without per-key matching, agree: the typed pane's frames during
the flood wait p50 0.2 ms and p95 22 to 37 ms on the hub, 85 to 92 % of it for room. Option 2 was measured before (t-562 in
`docs/design/performance.md`, "Where the rest waits"): a 128 KiB or 64 KiB budget took about 7 ms off the echo's p95.

**So, by question 2's answer, option 1 is not built:** it could take off at most the wait for room, about a sixth. Option 2 reaches part
of the larger share for about 7 ms, and costs a window's throughput over a slow link (open question 1). What remains needs no
decision now; it is tracked in `docs/backlog/follow-ups.md` ("Input behind other panes' output"). The bench cases below stay written
for a later build.

**1. The change.** For a short time after a window sends input to a terminal, small output frames of that terminal to that window may go
out even when the window has no room left, up to a small overdraft:

- **Which frames.** Output (kind 0) of a terminal on a relay of the window whose `TerminalInput` for that same node and terminal the hub
  forwarded within the last **250 ms** (`ECHO_WINDOW`). The hub sees each `TerminalInput` as it passes it on, and each relay records its
  client and terminal (`router.rs` `Relay`), so the window's relays of that terminal are found without the node. A snapshot, history,
  resize or exit frame never passes: those follow the credit as before. A frame from another window's input never counts for this one.
- **How small.** At most **4 KiB** of payload (`ECHO_FRAME_MAX`). An echo is a few bytes; a shell's or an agent's redraw of its input line
  is under 2 KiB. A larger frame waits for room as before, so typing into a flooding pane gives it nothing past the credit.
- **How much.** The frame is counted against the room as every frame is, and may take the room down to **−32 KiB** (`ECHO_OVERDRAFT`),
  never further. The window's next credits pay the overdraft back first, and no other frame is sent until the room is above 0 again. So
  a paced window never has more than `RELAY_BUDGET + ECHO_OVERDRAFT` (288 KiB) in flight, whatever the window types or the terminals print.
- **Where in the order.** In the input window, the head of the typed terminal's own queue is taken before the fair queue's turn (a lane
  in front of it, `router.rs` `ClientQueue`), and only while that head qualifies. A terminal's own output never reorders: a small frame
  behind one too large to qualify waits with it, since sending it first would scramble that terminal's byte stream. Only the order
  across terminals changes, and their streams are independent. The fair queue is otherwise unchanged.
- **What the hub keeps.** One "last input" instant per window and terminal, on the monotonic clock, dropped after 250 ms or when the
  relay ends, so it cannot grow with idle subscriptions.

**2. Why it cannot starve the others.** Every frame still counts: what the echo takes past the budget, the other terminals wait for once,
by at most 32 KiB of the window's reading (about 3 ms at 10 MB/s). The overdraft cannot grow, so it is a fixed debt, not a rate. A frame
passes only within 250 ms of a key into that very terminal, and only if it is small, so a flooding terminal cannot use it (its frames are
large), and a terminal that prints many small frames gets at most 32 KiB ahead before it waits like the rest. A window can only overdraw its own budget:
constant typing by a window allowed to type changes nothing for other windows, and costs the hub at most 32 KiB more in flight per
paced window. A window that does not pay with credits (an older window) is not paced and is not changed. A window that stops reading still gets nothing past 288 KiB, and falls
behind and is given a snapshot as before (ADR-0029). The hub refuses a viewer's `TerminalInput` before passing it on (`users.rs`
`viewer_may`), so a viewer opens no window. An input the node then refuses (a typing grant, ADR-0020) still opens one, and that is
harmless: it only lets the output of a terminal the window already watches, which it would receive anyway, go up to 32 KiB sooner.

**3. Options weighed.**
1. **The change above** (recommended if the measurement shows the wait for room). Hub only, a few lines in the relay pass and a lane in
   the fair queue. It removes the wait for room and nothing else.
2. **A smaller budget while a window types** (for example 64 KiB for 250 ms after its input). It shortens the bytes in flight ahead of
   the echo, which option 1 cannot, but it slows every pane of the window while the person types, and the floods' throughput then follows
   the page's round trip more closely. The lever if the measurement shows the bytes in flight.
3. **The page pays on arrival for the other panes while an echo is awaited** (window only). This ADR's build measured paying on arrival
   as moving the backlog into xterm's buffers (p95 300 ms in the browser), and t-3175 measured the page holding the other panes as no
   change; not proposed.

**4. The bench that proves it.** `crates/agora-hub/tests/flood_latency.rs`: (a) `a_keys_echo_while_five_other_panes_of_the_window_flood`
with a window that pays credits only after a delay (as xterm does) gains a case with the change, its p95 against today's; (b)
`a_paced_window_is_sent_no_more_than_its_credit` holds 288 KiB, the overdraft paid back first, and no frame other than the echo's sent
while the room is below 0; (c) a typed terminal whose small frames keep coming gets at most 32 KiB past the credit; (d) 250 ms after the
last key nothing passes; (e) on the typed terminal, a 6 KiB frame and then an echo leave in that order. Then `perf-panes.mjs 32` with `PERF_SPLIT` on gmktec and, with the graphics-card renderer, on the Mac
(`PERF_HEADED=1 PERF_GPU=1`): out → back p95 and the floods' rate, interleaved with today's build. Hub hot path: the benchmark result
goes in the commit message, and agent-249 reviews before the push.

**5. Questions for the maintainer.**
1. May a paced window have up to 32 KiB more than its budget in flight, for echoes only (this amendment's change to the bound)?
2. Build only after the measurement shows the wait for room, or build option 1 at once? (Recommended, agent-249 and the author: only
   after the measurement; if the bytes in flight dominate, option 1 adds a rule for nothing.)
3. The values (250 ms, 4 KiB, 32 KiB): fixed as above, or taken from measurements once built? (Recommended: fixed as written for the
   first build, revisited with the bench's numbers.)
