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
  connections, on Linux and macOS. Windows keeps today's behaviour (a follow-up records it; its ideal-send-backlog notification is the
  nearest equivalent and needs its own measurement).
- Behind a reverse proxy or `tailscale serve` the cap bounds only the hop to the proxy, as ADR-0139 said of its option 2.
- The hot paths change by one `setsockopt` at connect; the measurement stays in `preview_priority.rs` (`--ignored`), and the build
  step's commit carries its numbers before and after (ADR-0022).
- Option 1 adds the dependency edge `agora-hub` → `agora-platform`.

## Questions for the maintainer

1. Option 1 (with the edge), 2 (a hook from the binary) or 4 (the node's side only for now)?
2. 16 KiB, as measured, or another size?
