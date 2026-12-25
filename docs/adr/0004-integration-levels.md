# 0004. Integration levels L0–L3; prefer structured state
Status: Accepted
Date: 2026-11-06

## Context
New coding agents appear constantly. Screen-scraping agent UIs breaks with every UI update and with
localized agent UIs. Many agents now speak the Agent Client Protocol (ACP); some do not.

## Decision
Four integration levels: L0 generic terminal, L1 declarative manifest, L2 ACP, L3 external adapter process
in any language. Reported state beats screen-derived state. Manifests and adapters are distributed through
a signed registry, not compiled into the binary.

## Consequences
- Supporting a new agent never requires a core release.
- Two UI modes for agents (native terminal and structured view), selectable per agent.
- The adapter protocol becomes a public, versioned API.

## Status of the build (2026-12-13, t-6776)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- 2026-12-25 (t-15503, the maintainer's rule that changing over to a new version needs nothing from the person, decided openly by the
  leader): a file in the node's manifests folder replaces the built-in kind of its name (docs/specs/agent-manifest.md), except an
  unchanged copy of a manifest a release shipped that is older than the built-in one, which is passed over and left in place. A changed
  file still wins.
- "Not compiled into the binary" is true of third-party adapters only: the shipped manifests and the ACP registry kinds are compiled in (`crates/agora-node/src/manifests.rs`, `BUILT_IN`), and the signed registry (ADR-0044) adds kinds to them.
