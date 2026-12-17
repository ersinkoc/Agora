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

## Amendment B. Linux release size and CLI optimization

Status: Accepted
Date: 2026-12-18 (maintainer's answer to the leader's list, relayed by agent-224)

The Linux single binary with embedded web assets may occupy **41,000,000 bytes** before packaging.
This replaces the Linux limit in Amendment A. The limits remain 40 MB on macOS and 48 MB on Windows.

In the shared `release-lto` profile, set `opt-level = "s"` only for the entry package `agora` and preserve symbol
stripping with `strip = true`. Keep `agora-tui` and the other packages at level 3. Local `--release` builds and
ordinary benchmark builds keep their existing settings.

The [Linux x86_64 measurements](../reviews/2026-12-17-linux-release-size.md#release-profile-experiments)
(t-9975, Rust 1.99.1, baseline `86d55e0f4`) compare each alternative with the same embedded build.

| Package overrides | Bytes | Bytes saved |
| --- | ---: | ---: |
| None | 43,462,000 | 0 |
| **`agora` at `s`** | **40,660,848** | **2,801,152** |
| `agora` and nine others at `s` | 40,556,152 | 2,905,848 |
| `agora` at `z` | 40,159,992 | 3,302,008 |
| `agora` at `z`, nine others at `s` | 40,126,712 | 3,335,288 |
| `agora` and `agora-tui` at `s` | 39,198,584 | 4,263,416 |
| Those two and eleven others at `s` | 39,086,832 | 4,375,168 |

The chosen build leaves 339,152 bytes under the new limit. Every measured build that kept the TUI at level 3
exceeded 40 MB. Optimizing both the CLI and TUI for size raised the
[median board draw time](../reviews/2026-12-17-linux-release-size.md#why-the-two-package-candidate-was-rejected)
from 200.878 to 214.185 µs per frame (+6.62%, above the 3% tolerance). The thirteen-package trial had no draw
timing. The existing runtime performance budgets still apply.

## Consequences
- A benchmark harness with simulated nodes, clients, and fake agents is built in Phase 0/1, before features.
- Some features will be designed around budgets (for example local-first clients, direct data path).

## Status of the build (2026-12-13, t-6776)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- "CI fails on regressions above 10%" is built (c701b75a2, t-6745): `bench.yml`, started by hand, builds the base too and fails on a regression over 10%. Before it, the compare steps ran only on pull requests, which this project does not use.
