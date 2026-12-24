# 0193. A link keeps little unsent in the kernel, so a keystroke is not held behind a preview
Status: Accepted 2026-12-18 (the maintainer, about 23:35, relayed by agent-224: "adr ler için önerilerini onaylıyorum"), option 1 at 16 KiB
Date: 2026-12-18
Task: t-10803

Proposed by blackview/agent-279 for the project leader (agent-224), from the follow-up "Hub step 3, left" of
[ADR-0088](0088-preview-an-agents-local-web-server-in-the-window.md) (`docs/backlog/follow-ups.md`, Previews): "over a slow link the kernel's send
buffer can still hold preview bytes ahead of a command (bounded by the credit windows): measure on a real remote node and, if needed,
cap the link's send buffer or pace preview frames". It adds a crate dependency edge, which AGENTS.md puts to the maintainer.

**Decided:** option 1 at 16 KiB, the edge `agora-hub` → `agora-platform` allowed. Built by agent-279 after t-10801, read by agent-249,
with numbers before and after in the commit.

## Context

ADR-0022 makes "input beats output" a requirement, and ADR-0088 Amendment A gives preview bytes the lowest priority on a link: the
hub's node link (`crates/agora-hub/src/server/node.rs`) and the node's uplink (`crates/agora-node/src/uplink_client.rs`) write a
preview frame only while no command, answer or terminal frame waits. That holds in their own queues. But a write returns as soon as
the kernel has taken the bytes, and the kernel takes as much as the connection's credit allows (a node's preview window is 256 KiB a
connection, `preview::Budgets`), so on a slow link a keystroke written after them waits until they have left.

Measured on 2026-12-18 with `crates/agora-hub/tests/preview_priority.rs`
(`a_command_over_a_slow_link_waits_for_what_the_kernel_holds_of_a_preview`, release build, blackview): the hub's real node link to a
fake node through a userspace link shaper (10 Mbit/s and 20 ms each way, its receive buffer small so that only the hub's send buffer
queues), the preview honouring credit as the hub does. A command's round trip, p95:

| Preview flowing toward the node | Today | With 16 KiB unsent at most (`TCP_NOTSENT_LOWAT`) | With 64 KiB |
| --- | --- | --- | --- |
| none | 42.6 ms | 42.7 ms | 42.7 ms |
| 1 connection, 256 KiB window | 244 ms | 123 ms | 182 ms |
| 6 connections (a page load) | 1.47 s | 122 ms | 182 ms |
| 1 connection, no window | 4.95 s | 123 ms | — |
| loopback (the first test, 1.7 GB/s) | 3.3 ms | 1.0 ms | 0.9 ms |

Today a command waits behind one credit window for every open preview connection (or the whole send buffer, 4 MiB on Linux, when
nothing bounds it). Capped, it waits a constant 80 ms over that link (16 KiB and what is on the wire), and the preview still carries
the link's full rate (1.06 of 1.25 MB/s with and without the cap). The 16 and 64 KiB rows were measured with the option set by the
test on the hub's accepted socket, not yet by the hub.

The same holds the other way: a machine sends a page's bodies to the hub on its uplink, and an agent's echo waits behind them.

## Options

1. **Cap the unsent bytes on both ends of a link (`TCP_NOTSENT_LOWAT`, 16 KiB).** A function in `agora-platform`
   (`limit_unsent(socket, bytes)`: Linux and macOS set the option; Windows has no such option and keeps today's behaviour), called
   where the link already sets `TCP_NODELAY`: the hub's accepted sockets (`server/accept.rs`: a node's link and a window's, whose
   terminal output also shares the link with preview bodies) and the node's dial (`uplink_client.rs` `dial_hub`). Needs the new edge
   `agora-hub` → `agora-platform` (socket options are platform code; ADR-0139 named the same edge for its option 2 and chose credits
   for that case).
2. **The same, without the edge.** The hub takes a socket hook from its caller (`ServerState` or the accept loop's options), and the
   `agora` binary passes `agora_platform::limit_unsent`. No new edge, one more field to thread; a hub embedded elsewhere (tests) runs
   without the cap unless it passes the hook.
3. **Pace preview frames in user space.** The link sends a preview frame only when the bytes it already sent have had time to leave
   at the measured rate. No platform code, but the rate has to be estimated (and is wrong on a link whose rate changes), and it slows
   previews on a fast link.
4. **Only the node's side now.** `agora-node` already depends on `agora-platform`, so the uplink can take the cap without a
   decision; the hub's side (a keystroke toward the node, a window's terminal output) waits.

## Recommendation

Option 1, at 16 KiB: one socket option where `TCP_NODELAY` is set today, measured to remove the wait without slowing a preview, on
both directions. Option 2 if the maintainer prefers the hub to stay free of platform code.

## Consequences

- A keystroke, an echo or a command waits for at most 16 KiB of preview bytes in the kernel, whatever the number of preview
  connections, on Linux and macOS. Windows keeps today's behaviour (its build note below; its ideal-send-backlog notification is the
  nearest equivalent and needs its own measurement).
- Behind a reverse proxy or `tailscale serve` the cap bounds only the hop to the proxy, as ADR-0139 said of its option 2.
- The hot paths change by one `setsockopt` at connect; the measurement stays in `preview_priority.rs` (`--ignored`), and the build
  step's commit carries its numbers before and after (ADR-0022).
- Option 1 adds the dependency edge `agora-hub` → `agora-platform`.

## Questions for the maintainer

1. Option 1 (with the edge), 2 (a hook from the binary) or 4 (the node's side only for now)?
2. 16 KiB, as measured, or another size?

## Build note: windows are left out, by measurement (2026-12-19)

The build caps a machine's link only: on the hub, a connection whose peer presents a certificate (`server/accept.rs`, right after the
TLS accept), and on the node, its dial of the hub (`uplink_client.rs`). A window's socket keeps the kernel's own buffer. The reason was a
measurement: in t-5252, `TCP_NOTSENT_LOWAT` alone at 32 and 128 KiB on window sockets dropped 9–14 full-speed windows a run (with slow
windows and phones beside them), and the table above covered only the hub's socket toward a node. Recorded with the leader's word
(agent-224, 2026-12-19), who tells the maintainer.

**Measured with the build** (blackview, release builds of `a23882c1c` before, the build, and an experiment capping every accepted
socket; one perf window, nothing else running):

| | Before | The build | Every socket |
| --- | --- | --- | --- |
| `preview_priority`, 10 Mbit/s and 20 ms each way, command p95 with 1 / 6 preview connections | 243 ms / 1.47 s | 122 / 122 ms | — |
| the same, the preview's rate | 1.08 MB/s | 1.06 MB/s | — |
| `preview_priority` on loopback, command p95 while a preview floods | 2.8 ms (2,026 MB/s) | 0.9 ms (1,647 MB/s) | — |
| `perf-relay.mjs` (real hub, node and Chromium), keystroke to echo frame p95 | 1.3 ms | 1.2 ms | 1.2–1.3 ms |
| the same, one pane's output at the page / four panes' | 28.9–29.0 / 27.3–29.2 MB/s | 28.2–28.3 / 30.2–30.4 MB/s | 24.8–28.3 / 29.9–30.0 MB/s |
| `perf-hub-fanout.mjs` rows 2 / 4 (50 windows, 5,200 events/s), catch-up p95, 2 of 3 runs | 64–68 / 44–50 ms | 72–80 / 47–56 ms | 63–84 / 50–85 ms |
| the same, windows dropped / hub peak RSS | 0 / 62 and 83 MiB | 0 / 62 and 82–83 MiB | 0 / 66–67 and 96 MiB |

The second fanout run had one spike of 0.5–1.3 s in each of the three builds, the build before included, and is left out (its windows
still all kept up). Row 2's p95 with the build (72–80 ms) is above this window's before (64–68 ms) but inside what the unchanged
build gave in t-10801 that day (72–91 ms on a quiet machine); the fanout's nodes are synthetic, so only the hub's side of the cap is in
these rows. Capping every
socket dropped no full-speed window here, but it held about 13 MiB more in the hub at 4,095 cards, and t-5252's drops were with slow windows
and phones beside them, which these rows do not have. Windows are therefore decided with t-6736's slow-window row measured with the cap
on (`docs/backlog/follow-ups.md`); until then this note stands.

## Build note: no effect measured on macOS (2026-12-19)

On macOS the option is set and reads back as 16 KiB, but the shaped test showed no change: `preview_priority` at 10 Mbit/s and
20 ms each way, on a release build of `4acbb1760` (agent-14, a MacBook Air), gave a command p95 of 279 ms / 1.126 s with one / six
preview connections without the cap (`AGORA_SHAPE_UNSENT=0`) and 276 ms / 1.131 s with it. The setting stays, as it is harmless; why
it does nothing there was not yet known (the next note says it). One candidate is that macOS uses the option only to report the
socket writable later, while a write that does not wait for that still fills the send buffer; others are `SO_SNDBUF` or the test's
shaper on macOS. Until then the gain is measured on Linux only.

## Build note: why macOS shows no effect, and what else was tried (2026-12-19)

macOS uses the option only to report a socket writable, and a tokio write fills the send buffer (about 280 KiB) anyway. Measured from the
Mac to blackview over Tailscale (5.6 ms round trip, direct on the LAN; t-10912) with a small sender and receiver: a preview stream under a
256 KiB credit window, a keystroke every 50 ms between its chunks, echoed at once. Keystroke round trip p50 / p95, and preview MB/s:

| Sender (Mac) | Reader unlimited | Reader 10 Mbit/s |
| --- | --- | --- |
| as built (`TCP_NOTSENT_LOWAT` 16 KiB, same as none) | 6.9 / 10.5 ms, 32 MB/s | 144 / 164 ms, 1.27 MB/s |
| `SO_SNDBUF` 16 KiB | 5.7 / 8.2 ms, **2.8 MB/s** | 26 / 40 ms, 1.26 MB/s |
| `SO_SNDBUF` 64 KiB | 6.3 / 8.7 ms, 9.7 MB/s | 93 / 106 ms, 1.27 MB/s |
| `SO_NWRITE` pacing at 16 KiB | 4.9 / 7.6 ms, **2.9 MB/s** | 31 / 43 ms, 1.25 MB/s |
| `SO_NWRITE` pacing at 64 KiB | 5.8 / 8.9 ms, 9.8 MB/s | 121 / 153 ms, 1.27 MB/s |

A fixed 16 KiB fixes the slow link and costs nine tenths of the throughput of a fast link with a few ms of round trip. Pacing at 16 KiB plus
the delivered rate times the round trip seen before the preview did better on the fast link (6.5-8.9 MB/s) but was unstable on the slow one
(p50 22-119 ms between runs). Nothing was built. The two scripts were not kept in the repository.

## Build note: Windows (2026-12-19)

Windows has no `TCP_NOTSENT_LOWAT`. On WHITE (t-11029, release build of `preview_priority`'s shaped test at 10 Mbit/s and 20 ms each way, two
runs each) the hub's socket keeps a 64 KiB send buffer and the same ideal send backlog, and a command's p95 is 199-202 ms with one preview
connection and 254-559 ms with six. A fixed `SO_SNDBUF` of 16 or 32 KiB gives 182-187 ms (one outlier of 514 ms), and loopback throughput
did not change measurably (146-248 MB/s). Nothing was built: `SO_SNDBUF` also bounds the bytes in flight and turns off Windows' own growth
of the buffer (256 KiB on loopback), which caps a long fast link. The shaper needs `timeBeginPeriod(1)` there: without it the test ran at
0.53 MB/s, not 1.25.

Left so on both systems: behind a preview on a slow link a keystroke waits about 200 ms on Windows and about 150 ms from a Mac, against
122 ms on Linux. Reopen only with a limit that follows the link's rate and is steady on a slow one.
