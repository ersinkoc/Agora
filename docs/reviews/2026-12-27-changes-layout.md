# Changes layout switching on AERO (t-15908, 2026-12-27)

Changing a large diff from unified to side by side remounted `FileBody`, because its React key included the layout. That discarded its
memoized diff work and syntax colours and started colouring the same file again. The change keys it by file path. The row window
remeasures on a changed layout or row count, so switching at the end of the file still shows the last line after the row count shrinks.

The initial 3,000-row preview, browser Find, selection and copy remain as before. No controls or routes move. The existing
`e2e-changes-large.mjs` assertion remains 100 ms (twice its default 50 ms setting). The [product performance budgets](../design/performance.md)
remain unchanged, including the 50 ms main-thread requirement. The remaining stalls below are not waived.

## Method

AERO, Windows, Intel Core i9-11980HK, 16 logical processors, headless installed Chrome 159.0.8154.113. The production web build is from
round 37 tree `418f90365d62f5ae0f3c318b0beb4b9e9065ed2b`, with the layout change applied for B. Node and fake-agent are one fixed debug
build of that source with the t-15896/t-15897 test-fixture changes, debug assertions retained and debug symbols/incremental compilation
off. The harness serves the selected production web directory. These results do not compare absolute speed with blackview's release
node and Chrome 160 on Linux.

The before/after `ChangesView.tsx` SHA-256 values are:

- A: `98dfe7ab7ccc092155748fabfbce33cfe917bd24b5702bdd11cf8cbce51aff21`.
- B: `cff1f16b7ac724796bf0ef6d1c82e6d4f6cc89d574e11761b75292ba2d962e89`.

The scenario is the existing real-node browser script: a 10,000-line file rewritten as a 20,000-row diff. An added diagnostic observer
records each long task and Chrome's thread-time performance counters. It leaves the actions, settling interval and assertion intact.
Each condition has three fresh-stack runs, all at Windows normal priority. Loaded runs add 12 normal-priority CPU worker processes;
this is controlled CPU load, not a reconstruction of four parallel browser scripts. Workers are stopped and joined after each group.
System CPU is sampled once per second with `GetSystemTimes` and reported over each whole run, rather than as an action-time load.

The order was A alone, A loaded, then a production build of B, B alone, B loaded. No other heavy job ran on AERO. All 12 attempts reached
all three measured actions. The original blackview comparisons changed both concurrency and Unix nice level; those numbers motivated
this investigation but cannot separate those two variables.

## Raw before/after results

Milliseconds from the browser's Long Tasks API, shown as Show all / side by side:

| Source | Condition | Run 1 | Run 2 | Run 3 | Mean system CPU per run |
| --- | --- | --- | --- | --- | --- |
| A | Alone | 75 / 78 | 66 / 70 | 61 / 71 | 18.00%, 18.56%, 16.21% |
| A | 12 workers | 107 / 125 | 112 / 129 | 117 / 120 | 84.65%, 88.36%, 86.23% |
| B | Alone | 54 / 0 | 59 / 0 | 55 / 0 | 12.44%, 12.51%, 11.09% |
| B | 12 workers | 107 / 84 | 114 / 79 | 106 / 90 | 86.52%, 84.55%, 84.64% |

**Zero means no recorded task over the API's 50 ms threshold, not zero work.** Loaded side-by-side median fell from 125 to 84 ms
(32.8%). Across the full click-to-settled observation phase, median renderer task thread time fell from 692.500 to 207.247 ms loaded,
and from 425.970 to 87.735 ms alone. These phase totals include work after the click, not just its single longest task.

All six alone runs pass the unchanged 100 ms assertion. All six loaded runs fail it: in B the remaining failure is Show all. This
change improves layout switching; it does not make the entire loaded scenario satisfy its assertion, nor the 50 ms product budget.
Show all follows a different path and is not claimed as an improvement here.

## Attribution and limitations

Separate original-source trace runs, one alone and one with 12 workers, included Chromium timeline events and JavaScript samples.
Events were bounded by the in-page before/after markers and selected on that renderer's main thread. The two wrappers of the same
task (`RunTask` and `ThreadControllerImpl::RunTask`) were counted once. For the selected longest tasks:

| Action | Condition | Task wall / thread CPU, ms | Non-overlapping wall time: JS / style-layout-paint, ms |
| --- | --- | --- | --- |
| Show all | Alone | 63.997 / 60.624 | 30.107 / 33.248 |
| Side by side | Alone | 67.832 / 64.769 | 22.119 / 45.262 |
| Show all | Loaded | 97.445 / 92.762 | 44.699 / 51.804 |
| Side by side | Loaded | 111.357 / 105.933 | 39.282 / 71.135 |

No GC event was recorded inside these selected tasks. Their thread time establishes substantial actual work; the elapsed increase
cannot simply be discounted as time waiting to be scheduled. Windows thread-clock granularity and profiling overhead prevent using
these differences as a precise estimate of descheduling time. Traced timings are diagnostic, not substituted for the untraced A/B.

The trace also contains a 195.250 ms alone / 325.841 ms loaded rendering task during initial file opening, mostly layout. The Long
Tasks API reported a different 54 / 113 ms task for that step, and the script only prints initial opening rather than asserting it.
The current observer therefore must not be described as a complete account of all rendering work. Future investigation should retain
the raw 100 ms gate while attributing rendering as well as script work.

An earlier stress pilot used 16 CPU workers at 100% CPU. Two of three attempts timed out during setup; only one reached the actions
(113 / 137 ms). Those two timeouts are not rendering samples and are excluded from the A/B. The later 12-worker A/B completed all
setups.

Raw AERO logs, per-second CPU samples, metadata/hashes and six trace files are retained in
`.temp_files/agent-12-changes-perf/`; `ab-summary.json` holds the 12 matched samples. Temporary artifacts are not tracked.

## Functional checks

A separate candidate real-browser run checks the last line after switching at the end to side by side, a 65-row window, the 125%
text scale, the Wrap explanation and the full changed-file list. It passes with no page error. Dark and light screenshots of that
exact candidate were inspected. A regression test uses the real colouring hook and checks that switching layouts reuses already
computed colours; it fails on the original remounting implementation.

The candidate's complete web unit suite passes: 859 test files, 7,677 tests. The original component fails the new colour-preservation
test by repeating the work after the first layout switch; the candidate passes it as part of that full suite.
