# 0023. Optional direct data path between client and node
Status: Accepted
Date: 2026-11-07
Accepted: 2026-11-07
Amends: 0002 (clients never connect to nodes directly)

## Status of the build

Not built (M3.8, 2026-12-03, `docs/design/performance.md`, "Through the hub relay on one machine"). The constraint below holds: the
relay is working and benchmarked. On one machine a key's echo through the hub is back in the page in 1.1 ms p95 (0.1 ms for the node
alone); over a LAN, with window and node on one machine and the hub on another, about 3.7 ms (measured 2026-12-01); output is drained
at about 29 MB/s for one pane and 35 MB/s for four, and the hub spends about 30 ms of CPU per MB it sends. Both meet ADR-0022. For a
hub farther away the hairpin is **estimated** (not measured) at `2 × RTT + ~1 ms`, inside 16 ms while the round trip to the hub is
under about 7 ms. So the direct path is left until a hub is used across a WAN with window and node together; that hairpin is measured
first, and the path is built if the echo passes 16 ms (follow-ups).

## Context
With a hub far away (for example a VPS in another region), a client and node on the same laptop or LAN would
send every keystroke and every byte of terminal output through the hub and back. That hairpin breaks the
interaction budgets in ADR-0022.

## Decision
- The hub remains the only control plane: authentication, authorization, state, events, approvals.
- For terminal streams and file transfers, the hub may broker a direct connection between a client and a node
  when one is reachable (same machine via local socket, or LAN via the node's direct listener).
- The hub issues a short-lived, scoped ticket; the node verifies it. Traffic on the direct path is
  authenticated and encrypted end to end.
- If the direct path fails or is unavailable, streams fall back to relay through the hub transparently.
- NAT traversal across the internet is out of scope for now.

## Consequences
- Local use is as fast as a native terminal even with a remote hub.
- Nodes may open an optional listener; it is off by default on public interfaces.
- The protocol needs ticket messages and a path-switch procedure that preserves stream ordering.

## Constraint
Before implementation, a spec defines the end-to-end encryption mechanism for the direct path (for example keys derived
from the hub-issued ticket and the node certificate). The relay path through the hub must be working and benchmarked first.
