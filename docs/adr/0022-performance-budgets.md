# 0022. Performance budgets are requirements
Status: Accepted
Date: 2026-11-07

## Context
The product must never feel slow, regardless of the number of agents, machines, projects, or clients.
Performance that is not measured degrades with every feature.

## Decision
- The budgets in `design/performance.md` are product requirements with the same weight as correctness.
- Every budget has a benchmark scenario; CI fails on regressions above 10% in hot-path scenarios.
- A change that cannot meet a budget needs an ADR that explicitly changes the budget.
- Phase exits include measured results for every budget relevant to that phase.

## Amendment A. Windows binary size and release linking

Status: Accepted
Date: 2026-12-11

The single binary with embedded web assets has a 48 MB budget on Windows and a 40 MB budget on Linux and macOS.
Windows x64 binaries carry unwind records generated in `.xdata` and indexed by `.pdata`. These PE records account for much of the
Windows size difference.
The [binary size measurements](../design/performance.md#binary-size-with-web-assets) record this overhead.

The release workflow builds the single binary with the `release-lto` profile, which inherits `release` and sets fat LTO.
Local `--release` builds, benchmark builds, and CI keep thin LTO. The longer link applies to the published binary.

## Consequences
- A benchmark harness with simulated nodes, clients, and fake agents is built in Phase 0/1, before features.
- Some features will be designed around budgets (for example local-first clients, direct data path).
