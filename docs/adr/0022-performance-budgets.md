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
[Amendment C](#amendment-c-the-entry-packages-level-reaches-the-whole-program-linux-0387-is-over-again) raises the Linux limit to
**42,000,000 bytes** from 2026-12-19.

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

## Amendment C. The entry package's level reaches the whole program; Linux 0.3.87 is over again

Status: Accepted, option B (2026-12-19)
Date: 2026-12-19 (t-10866, agent-279; the leader took it to the maintainer)

**Finding.** Under fat LTO the link-time pass over the whole program runs at the level of the crate being linked, so the entry
package's `opt-level` is in effect the level of every crate's code in the published binary, not of `agora` alone. Amendment B's
"keep `agora-tui` and the other packages at level 3" does not hold. Evidence, unstripped `release-lto` builds of `4acbb1760`: moving
`agora` from `s` to `z` shrank `.text` by 708,044 bytes, of which `agora` itself 23,718; the rest came from `prost` (258,306),
`agora_tui` (78,649), `agora_hub` (76,025), `core` (66,886), `agora_node` (50,553) and `tokio` (26,188). Amendment B's own table
already showed it: `s` on `agora` saved 2.80 MB, more than the crate's whole 1.83 MB of code. The 2026-12-17 draw test that rejected
`agora-tui` at `s` linked no `agora`, so it could not see this. Measured now through a link whose last crate is `agora` (a board of
60 cards drawn on a 200 × 60 `TestBackend`, CPU 4, 3,000 frames, 12 interleaved runs each): no override 418.4 µs per frame, the
shipped `s` 425.0 (+1.6 %), `z` 430.2 (+2.8 %). The shipped build is inside the 3 % tolerance.

**The size.** The published 0.3.87 x86_64 executable is 41,380,600 bytes, 380,600 over Amendment B's 41,000,000 (0.3.86: 113,976
over). A stripped local build of `af12aa438` is 41,393,784 with `s` and 40,869,752 with `z` (130,248 under). The last two releases
grew 367,616 and 266,624 bytes. Between 0.3.85 and `4acbb1760` code grew 535,228 bytes, spread over about a dozen modules of
10–35 KB each (`agora_node::daemon`, `agora_adapters::manifest`, `agora_node::mesh_server`, `agora_hub::hub`, `agora_protocol::v1`,
`agora_node::supervisor`, `agora_node::doctor`, `agora::tuicmd`, …); no single cut undoes it.

**`z` against `s`, measured** (unstripped `release-lto` builds of `4acbb1760`, blackview, one perf window, runs alternating):

| | `s` (shipped) | `z` |
| --- | --- | --- |
| board draw, µs per frame, median of 12 | 425.0 | 430.2 (+1.2 %) |
| `perf-relay.mjs`, keystroke to echo frame p95, 7 runs | median 1.7 ms (1.4, 1.4, 1.5, 1.7, 3.9, 5.4, 5.6) | median 2.6 ms (1.4, 1.5, 1.9, 2.6, 4.3, 5.0, 5.1) |
| the same, p50 | 1.0 ms in all 7 | 1.0 ms in all 7 |
| the same, node CPU per MB of output, four panes / one pane, median | 30.4 / 25.8 ms | 31.3 (+3.0 %) / 25.8 ms |
| the same, output at the page, four panes / one pane, median | 18.6 / 17.0 MB/s | 19.4 / 17.0 MB/s |
| `perf-hub-fanout.mjs` row 2, delay p95, 2 runs; drops | 65, 70.7 ms; 0 | 75.1, 70.3 ms; 0 |
| `perf-hub-start.py`, first start / restart, median | 105–110 / 65–67 ms | 105–109 / 68–69 ms |
| `agora --version`, p50 of 300 | 2.49–2.64 ms | 2.50–2.64 ms |
| [release smoke test](../fordevs/rc-smoke.md) | — | 17 of 17 |

Both builds' echo p95 fall in two clusters (about 1.5 and about 5 ms), so the medians differ by which cluster a run lands in.

**Options.**
- **A.** `z` on the entry package: under the limit by 130,248 bytes, about half of one release's growth. Costs about 1 % on the
  draw and 3 % of node CPU per MB of output with four panes, nothing measurable elsewhere.
- **B.** Keep `s` and raise the Linux limit to 42,000,000 bytes: 606,216 bytes of room on today's build, about two releases.
- **C.** A and B together.
- **D.** Cut code. Candidates, none measured: the derived TOML reader of an agent manifest (`Manifest`'s `visit_map`, 228,884
  bytes), the protocol's `prost` code (2.51 MB), `Node::start_inner`'s largest closure (131,161 bytes).

**Recommendation: B, with D as a card.** `z` buys less than one release for a cost near the tolerance, and the growth is features,
not waste. Whatever is chosen, a native `z` build with `status` on macOS and Windows is owed before it ships (the profile is shared).

**Decision (2026-12-19).** The maintainer accepted the recommendations of the leader's list ("önerilerine evet", about 10:30, relayed
by agent-224, Mesh message `m-1797643264472509`): **option B**. The entry package keeps `opt-level = "s"` and the Linux limit for the
single binary with the web client embedded is **42,000,000 bytes** before packaging; macOS (40 MB) and Windows (48 MB) are unchanged.
The published 0.3.87 x86_64 executable (41,380,600 bytes) is 619,400 bytes under it; main had grown to about 41,544,000 by
474c794e4 the same day (about 456,000 under; t-10993, measured with the published profile's stripping). Nothing changes in the build, so the native `z`
build owed only for options A and C is not needed. Code cuts (option D) stay a card: t-10993 measures what they would save.

## Consequences
- A benchmark harness with simulated nodes, clients, and fake agents is built in Phase 0/1, before features.
- Some features will be designed around budgets (for example local-first clients, direct data path).

## Status of the build (2026-12-13, t-6776)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- "CI fails on regressions above 10%" is built (c701b75a2, t-6745): `bench.yml`, started by hand, builds the base too and fails on a regression over 10%. Before it, the compare steps ran only on pull requests, which this project does not use.
