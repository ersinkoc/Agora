# Embedded web performance on Linux, 17 December 2026

[ADR-0022](../adr/0022-performance-budgets.md) and [the budgets](../design/performance.md)
apply to this audit (t-9942). The installed Linux x86_64 v0.3.82 executable
(tag at `98b949f41`, SHA-256 `ad4ebe2b715ec5c4bf5829dab7751bf4caaef87debe2c81064cc579b68d8b8a0`)
served its embedded assets. Each scenario started a disposable hub and node
on blackview, AMD Ryzen 5 7430U, Linux 7.0.0-44-generic. The browser was
headless Chromium 160.0.8195.19 at scale 1, 1440 × 900 except for the
1920 × 1080 terminal grids. WebGL used ANGLE SwiftShader. All connections
stayed on the machine. The timings are for one browser window.

## Findings

| Scenario | Measurement | Target and interpretation |
| --- | --- | --- |
| Signed-in Home, empty HTTP cache | LCP p50 / p95 168 / 188 ms, 963,087 B transferred | ≤ 1,500 ms, within budget |
| Same window, warm cache | 128 / 164 ms, 2,506 B | ≤ 500 ms, within budget |
| Four terminals, 100 keys | p95 send to reply 1.5 ms, key to changed text 20.3 ms, key to next frame 34.9 ms | 16 ms local target exceeded on screen, check hardware in t-9976 |
| Twelve terminals, 100 keys | 1.4 / 19.8 / 34.1 ms respectively | Same qualification, t-9976 |
| One noisy terminal and 20 active | 600 intervals in 10.133 s, 59.2 fps, p95 16.8 ms, max 33.4 ms, no long tasks | Missed steady 60 fps, met the 50 ms task ceiling. Follow-up t-9977 |
| Home to Board, 300 tasks | p50 / p95 19.1 / 28.8 ms to first page. All 300 displayed while scrolling, 300 frames in 5 s, p95 16.7 ms, max 16.8 ms | Within 50 ms as a local switch comparison. No separate 300-card threshold |
| Office, idle, zero agents | p50 / p95 frame interval 133.4 / 150.1 ms, callback 0.4 / 0.8 ms | Within the 8 ms callback reference. No separate Office frame interval budget |
| Office, eight changing agents | 150.1 / 183.3 ms intervals, 0.6 / 2.5 ms callbacks | Same qualification. Software rendering was visibly slow |
| Home after 30 minutes idle | 16.18 MB used JS heap, 404.2 MiB summed renderer RSS | No browser memory limit specified |
| Linux single binary | 43,255,160 B | 40,000,000 B, over by 3,255,160 B. Follow-up t-9975 |

## What the tests measured

The harness was [browser-harness.mjs](../../scripts/browser-harness.mjs) with
`web: null` and the installed build copied to temporary storage. The
measurements used local script variants. The following details describe
the changes needed to repeat them.

- **Load.** Start with a signed-in empty project. Navigate from a blank
  page to Home 20 times in pairs, clearing Chromium's HTTP cache before
  each cold navigation. Record the last largest contentful paint (LCP)
  observed through 600 ms after Home has text and navigation buttons.
  Time starts at browser navigation, excluding browser and service startup.
  Sum same-origin navigation and resource timing `transferSize` at that point.
  This includes estimated headers and excludes live socket traffic. Assets
  account for 960,581 B cold and zero warm. For 20 observations the
  repository's sorted zero-based index of floor(0.95 × count) selects the
  worst sample.
- **Echo.** Use the [pane test](../../scripts/perf-panes.mjs) with imported
  two-by-two and four-by-three layouts bound to local shells. Dispatch a
  key into one pane, wait for changed xterm text and the following animation
  frame, then pause 30 ms. All 100 keys appeared in each grid. Instrument
  the page's socket as in `PERF_SPLIT`. Repeating with pauses cycling from
  20 to 42 ms gave 34.5 ms p95 to frame in both grids. The biggest delay
  follows the reply. Two software frames match earlier headless results.
  This measures the local hub route. The document's direct-path target
  needs a separate hardware check.
- **Fanout.** In a seven-by-three grid, 20 shells each wrote one line a
  second. One producer offered 5,005 bytes every 0.5 ms for 20,000 writes
  on a monotonic schedule. From Enter to the end marker the window saw
  100.1 MB of source output in 10.141 s (9.87 MB/s including startup and
  drain). Eight animation frame intervals exceeded 25 ms. A shorter
  run had one such interval in 309. Compare a hardware trace before
  attributing the gaps to terminal processing.
- **Board.** Adapt [the scroll test](../../scripts/e2e-board-scroll.mjs)
  to twelve disposable agents with 25 open tasks apiece. Warm up once,
  then switch from Home 20 times. Time the click through the first
  animation frame after the first 50 cards appear. Use Show more five
  times and scroll Backlog from top to bottom over five seconds.
- **Office.** Run [perf-office.mjs](../../scripts/perf-office.mjs) with
  zero and eight agents at the overview, 762 × 794 canvas. After five
  seconds, collect successive animation frame timestamps as well as
  callback costs for ten seconds. No callback exceeded 8 ms. Chromium
  recorded 74 and 63 long tasks respectively (max 158 and 181 ms).
  SwiftShader software drawing is a likely contributor, consistent with
  previous measurements. These numbers cannot predict hardware GPU times.
- **Idle.** On a fresh Home page with no agents, sample Chromium
  `Runtime.getHeapUsage` and Linux `VmRSS` for the three Chromium
  renderer processes at 0, 5, 15 and 30 minutes. Use the solo repeat
  because a build overlapped part of the preliminary series. Used JS
  heap was 16.28, 14.72, 15.46 and 16.18 MB. Summed renderer RSS was
  411.9, 397.2, 400.8 and 404.2 MiB. This sum can count shared pages
  repeatedly and excludes the browser and GPU processes. No forced
  collection. A single half-hour run cannot rule out a slow leak.

## Package size

The versioned [size check](../../scripts/check-web-size.mjs) on a rebuild
of the tag gave the following byte counts. Of 47 files, 46 responses including
all JS and CSS matched that rebuild byte for byte. The remaining response,
`plugin-frame.html`, has its policy filled in per host by the hub.
The detailed bundle section of the performance document records the raised
limits. The older summary table is stricter. Both sets pass.

| Bytes | Rebuild | Summary | Enforced |
| --- | ---: | ---: | ---: |
| Entry gzip | 191,326 | 207,000 | 207,000 |
| Window gzip | 713,151 | 732,000 | 761,000 |
| Session gzip | 904,477 | 935,000 | 972,000 |
| Office gzip | 204,040 | 213,000 | 221,000 |
| Embedded distribution estimate | 1,573,354 | 1,580,000 | 1,620,000 |

Even the whole embedded distribution estimate is smaller than the Linux
binary overage. Attribute the native code and data with a release-LTO
size comparison before choosing a change. No budget or runtime path
changed in this audit.
