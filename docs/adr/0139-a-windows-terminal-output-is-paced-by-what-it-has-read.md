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
