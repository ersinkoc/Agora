# Windows intermittent test checks (t-13511, 2026-12-22)

On WHITE, the tests came from a private archive of `7979a7389`, the 0.3.94 candidate under review.
Each case ran once alone, then 100 times in batches of four processes. The Rust cases used the
debug test executables from `cargo test --locked --no-run`, the full test name and `--exact --nocapture --test-threads=1`. The real shell fixtures used Git for Windows' `sh` on PATH. The fake agents used
the same toolchain, package cache and target directory throughout. The web case used the locked npm
dependencies and generated types, with one Vitest worker per process and the cache disabled.

| Case | Alone (s) | Parallel passes | Parallel p95 / max (s) |
| --- | ---: | ---: | ---: |
| Fifth webhook delivery | 0.33 | 100/100 | 0.66 / 0.77 |
| Team restatement, `src/net/team.test.ts` | 2.43 | 100/100 | 2.38 / 4.76 |
| Reachability of a checkpoint | 1.78 | 100/100 | 9.47 / 10.51 |
| CLI start, attach, resize and stop | 4.59 | 100/100 | 12.65 / 13.07 |
| Idle agent after reattachment | 5.53 | 100/100 | 6.00 / 8.57 |
| Status after a refused connection | 0.96 | 100/100 | 2.92 / 2.94 |
| Terminal input and close through the hub | 4.20 | 100/100 | 11.12 / 13.45 |
| Flicker detection before the test change | 11.56 | 98/100 | 19.65 / 22.93 |
| Input to a program that never reads | 5.09 | 100/100 | 8.86 / 10.11 |
| Flicker detection with a controlled clock | 2.24 | 100/100 | 7.08 / 8.68 |

All ten solo runs passed. The two failures came in the same four-process batch.
The old test's raw control recorded only `[Working, Idle]` on runs 97 and 100.

## How to miss the flicker

In a diagnostic copy, stop the supervisor's checks with `Node::hold_supervision` after both agents
report working. Continue inspecting the terminal buffers. At 679 ms the checks paused. The raw
screen showed all seven transient boxes between 1082 and 5918 ms, and the final box at 6321 ms.
Checks resumed at 6422 ms. The raw state went idle at 6522 ms and the same assertion failed.
This demonstrates one way to reproduce the symptom. The historical Windows failure lacks the
assertion and timing data needed to assign that cause.

The revised test uses the same real node and fake agents. Each frame clears the preceding screen.
Both terminals must show the expected marker before the test advances the supervisor's clock.
The raw control must report eight idle transitions and the gated agent exactly one. Removing the
gate in a separate negative control made the assertion fail with eight instead of one.
The repeated run used a freshly built executable after restoring the gate.

The durations include starting the process. A process time is not an individual assertion's elapsed
time. These are isolated repeats under concurrency, not a reconstruction of a complete historical CI
run. No test timeout was extended.

## Which failures could a pause explain?

The [earlier CPU governor evidence](../design/performance.md) concerns busy Windows applications.
The launcher recorded the result of `QueryInformationJobObject(NULL, 15, ...)` during each test
and checked `IsProcessInJob` on the test process at launch. The launcher saw no current job limit and none of the test processes reported membership at launch.
This sampling cannot establish the state of every later child. It gives no basis for assigning any
historical failure to the governor.

- The webhook report was a connection reset. An overdue first read can explain a timeout response,
  but that does not establish a reset.
- The web test reads a binary fixture and applies a hub restatement. The old five-second timeout
  alone does not distinguish scheduling delay from fixture I/O.
- The Git report did not preserve the error returned by `checkpoint_reach`. Capture that error if it returns.
- In the CLI case a late echo and an absent first letter are different observations. The test checks
  the first command's output and the resized terminal's `stty size` result.
- The idle reattachment case waits for the prompt, then clears the screen between two nodes.
  A delayed PowerShell start is one possible explanation, without a recorded failing screen to verify it.
- A supervisor handoff, a child refusing to start and a port collision can have similar symptoms.
  The front-door test now includes the process logs on failure.
- The old terminal relay report did not preserve the failing assertion.
- The detection test now uses 350 ms glimpses and a 600 ms gate. A pause of 250 ms or more could
  push one glimpse over the gate. The original Windows assertion is unknown. Agent-35 separately
  reported 200 successful macOS runs before this change (t-13495) and both cases passing in
  1.73 s with the new test on a private macOS export of the same candidate.
- The old control timing report named no test. We exercised the stalled-input case named in its note.
  A pass here cannot identify the original failure.
