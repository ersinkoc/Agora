# Performance: budgets and tactics

"It never stutters" is a product requirement (ADR-0022). This document turns it into numbers, the
architecture tactics that make them reachable, and how we measure them. Numbers are initial targets; they are
recalibrated at the Phase 2 and Phase 3 exits, never relaxed silently.

## 1. Budgets (p95 unless stated)

### Interaction
| Path | Target |
| --- | --- |
| Keystroke → echo, client and node on the same machine (direct path) | ≤ 16 ms (one frame) |
| Keystroke → echo, remote node | network RTT + ≤ 5 ms Agora overhead; with predictive echo, perceived ≤ 16 ms |
| Switch agent / project / tab in the window | ≤ 50 ms to render from local state |
| Terminal snapshot after switching to a terminal | ≤ 150 ms |
| Reported agent state change → visible in every client | ≤ 100 ms + network |
| Screen-detected state change → visible | ≤ 300 ms + network |
| Approval click → agent unblocked (same region) | ≤ 200 ms |
| Reconnect after a network flap | resumed in ≤ 2 s, no page reload, no lost events |

### Rendering (web and desktop client)
| Scenario | Target |
| --- | --- |
| One terminal at 10 MB/s output plus 20 other active terminals | steady 60 fps, no main-thread task > 50 ms |
| Project tree with 500 agents across 50 projects | scroll at 60 fps (virtualized) |
| Diff of 10,000 changed lines | first paint ≤ 300 ms, smooth scroll (virtualized) |
| File tree with 100,000 files | first level ≤ 100 ms (lazy) |

### Capacity and footprint
| Component | Target |
| --- | --- |
| Node | 50 concurrent agent terminals; idle CPU ≤ 1%; ≤ 50 MB base + ≤ 10 MB per terminal (default scrollback) |
| Hub on 2 vCPU / 2 GB | 100 nodes, 50 clients, 5,000 events/s sustained; ≤ 300 MB RSS |
| Cold start | node ≤ 200 ms; hub ≤ 500 ms; client first useful paint ≤ 1.5 s (≤ 500 ms cached) |
| Single binary incl. web assets | ≤ 48 MB on Windows, ≤ 42 MB on Linux, ≤ 40 MB on macOS (ADR-0022 Amendments A, B and C) |
| Web bundle | the sign-in entry ≤ 207 kB gzip, the window ≤ 776 kB gzip, both together (a window opened with a session) ≤ 987 kB gzip, the Office and its 3D renderer together ≤ 221 kB gzip, the whole app ≤ 1.86 MB as embedded; checked by every `npm run build` ([the web bundle's size](#the-web-bundles-size-t-6516-2026-12-12)) |

### Measured at the Phase 2 exit (node, Linux, development machine)

`cargo run --release -p agora-bench -- footprint` runs a real node with 50 terminals (`--terminals`) and checks the
budgets above; CI runs it as an informational step and stores `footprint.json`. Nothing was relaxed.

| Budget | Result | Note |
| --- | --- | --- |
| Node base memory ≤ 50 MB | 4 MB | node in-process, no terminals |
| Memory per terminal ≤ 10 MB | 0.14 MB idle, 3.9 MB with 3000 lines printed | default 2000-line scrollback; shells are separate processes and not counted |
| Idle CPU ≤ 1% | 0.2–0.4% | 50 idle terminals, supervision ticking |
| Node cold start ≤ 200 ms | 10 ms | start until the control socket answers a command, in-process |
| Keystroke → echo, same machine ≤ 16 ms | 0.06–0.2 ms p95 | node portion only (no client, no network) |

The first run found idle CPU at 8.7% and keystroke echo at 5 ms: every terminal actor woke 200 times per second to
poll for commands, and the supervisor copied a full screen per agent per tick just to read an exit status. Input,
resize and kill now go straight to the PTY on the caller's thread (`PtyControl`), the actor blocks on output, and
the supervisor reads the exit status without copying anything.

`footprint` prints two echo rows since 2026-12-24. "keystroke to echo" types each key right after the last echo; on Windows it mostly
measures the console, which holds its next drawing back for about 16 ms after it has drawn
([measured on AERO](../reviews/2026-12-23-aero-windows.md#key--echo-the-console-not-agora)). It is shown and not judged. "echo, console at
rest" leaves 40 ms between an echo and the next key, on Windows in `cmd` because Git's `sh` alone needs 8 ms and more for an echo there, and
is judged against the same 16 ms.

### How many agents a node's open files hold (macOS, 2026-12-24)

A node (debug build of `b9c9c967b`, no keeper, no hub) with plain terminal agents (`/bin/sh` running `sleep`) had 11 files open, and 8 more
per agent and 2 per open connection (counted with `lsof` at 0, 10, 30 and 60 agents). Given the 256 a macOS login may give, it started all 60
(491 files), since it raises its own limit to 10,240 (t-13471); by arithmetic that holds about 1,270 such agents. Where the hard limit is 256
too, the 30th was refused with the reason. Agents with a chat or mesh connections take more; windows through a hub were not counted. The
machine's terminals run out first: macOS gives 511 to all programs together, and a start then says so (t-14133).

### Windows node, hub and terminal holder under load (t-13076, 2026-12-22)

**Idle CPU exceeds the 1% node budget (F517980).** At 14 agents the node used 1.885% and 2.34% of one logical CPU,
and at 40 it used 3.15% and 3.36%. One agent was close to the limit (1.039% and 1.008%). Both zero-agent runs stayed
below it. The Linux Phase 2 result above (0.2–0.4% for 50 terminals) measures an in-process supervisor. This run also
includes the node's background workers and its live connection to the hub. It cannot isolate the cost of the OS.
macOS says the same (2026-12-25, tree `fb3aae252`, 10 cores, on mains, the owner's programs beside it): a node inside a test process,
release build, no hub, 40 held terminals whose shells set the alternate screen and the mouse and then slept, used 1.37% of one core
(12 windows of 20 s after 70 s of rest, 1.30 to 1.46%; process CPU time, the test around it included).

WHITE, Ryzen 9 9950X3D, 32 logical processors, Windows, release build of `d75a9fa13` with the web assets embedded.
Each run used a fresh home, loopback hub, one node and a single Git folder. Start with `--ui none`, launch the scripted
fake agents in that folder, settle for 20 seconds, then sample the same processes every 10 seconds for ten minutes.
CPU and write rates use each process's actual sample interval (599.38–600.05 seconds across 61 samples).
Idle agents wrote one line and slept. Busy agents each cleared the screen and wrote a 64-character line every 100 ms. The window run kept
Home open in headless Chromium at 1440 × 900 with 14 idle agents. A build started during setup for the second
40-agent run. That setup was discarded and repeated after the build stopped.

CPU is process CPU time divided by elapsed time, as in `bench/src/footprint.rs`. Arrows show first and last samples.
The Windows working set includes shared pages. Private bytes measure committed memory. The two can move independently.
Write rate is `GetProcessIoCounters` write bytes per minute (decimal kB), including pipes and sockets. Physical disk writes
were not measured separately. Each row represents one process. The two launch supervisors each used less than 0.01%
CPU. The fake agents and Chromium are outside these numbers.

| Agents | Process | Run | CPU % | Working set MiB | Private MiB | Handles | Threads | Write kB/min |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 idle | node | 1 | 0.414 | 42.74 → 42.95 | 8.43 → 8.36 | 242 → 237 | 34 → 32 | 0.01 |
| 0 idle | hub | 1 | 0.221 | 37.96 → 38.22 | 9.60 → 9.93 | 247 → 244 | 51 → 50 | 3.44 |
| 0 idle | node | 2 | 0.544 | 42.55 → 42.78 | 7.89 → 7.86 | 242 → 237 | 34 → 33 | 0.01 |
| 0 idle | hub | 2 | 0.352 | 38.13 → 38.38 | 9.90 → 9.92 | 246 → 243 | 50 → 49 | 3.44 |
| 1 idle | node | 1 | 1.039 | 46.41 → 46.87 | 12.80 → 12.95 | 254 → 249 | 37 → 35 | 0.38 |
| 1 idle | hub | 1 | 0.359 | 38.17 → 38.44 | 9.94 → 9.95 | 247 → 244 | 51 → 50 | 36.40 |
| 1 idle | hold | 1 | 0.052 | 36.09 → 36.18 | 2.54 → 2.50 | 133 → 132 | 6 → 5 | 1.49 |
| 1 idle | node | 2 | 1.008 | 46.56 → 46.80 | 12.90 → 12.80 | 254 → 249 | 37 → 35 | 0.38 |
| 1 idle | hub | 2 | 0.299 | 37.91 → 38.19 | 9.84 → 9.86 | 246 → 243 | 50 → 49 | 36.40 |
| 1 idle | hold | 2 | 0.070 | 36.07 → 36.16 | 2.53 → 2.50 | 133 → 132 | 6 → 5 | 1.49 |
| 14 idle | node | 1 | 1.885 | 74.60 → 76.32 | 68.27 → 69.73 | 371 → 366 | 76 → 74 | 5.18 |
| 14 idle | hub | 1 | 0.271 | 38.28 → 38.48 | 9.82 → 9.84 | 248 → 244 | 51 → 50 | 297.73 |
| 14 idle | hold | 1 | 0.104 | 36.59 → 36.70 | 3.38 → 3.36 | 224 → 223 | 19 → 18 | 198.02 |
| 14 idle | node | 2 | 2.336 | 74.81 → 46.27 | 68.59 → 68.97 | 371 → 367 | 76 → 75 | 5.23 |
| 14 idle | hub | 2 | 0.404 | 38.02 → 33.24 | 9.70 → 10.22 | 247 → 244 | 51 → 50 | 308.72 |
| 14 idle | hold | 2 | 0.195 | 36.60 → 16.93 | 3.38 → 3.37 | 224 → 223 | 19 → 18 | 198.26 |
| 40 idle | node | 1 | 3.148 | 131.98 → 127.63 | 180.74 → 182.03 | 606 → 600 | 156 → 152 | 14.74 |
| 40 idle | hub | 1 | 0.354 | 38.43 → 38.69 | 10.40 → 10.48 | 248 → 244 | 51 → 50 | 838.87 |
| 40 idle | hold | 1 | 0.328 | 37.17 → 37.25 | 4.65 → 4.62 | 407 → 405 | 44 → 43 | 1616.05 |
| 40 idle | node | 2 | 3.357 | 131.62 → 55.73 | 180.61 → 180.87 | 606 → 600 | 156 → 153 | 14.86 |
| 40 idle | hub | 2 | 0.331 | 38.41 → 20.27 | 10.13 → 10.16 | 247 → 243 | 50 → 49 | 898.91 |
| 40 idle | hold | 2 | 0.336 | 34.16 → 14.64 | 4.72 → 4.69 | 407 → 405 | 44 → 43 | 1617.72 |
| 14 busy | node | 1 | 2.375 | 76.28 → 102.88 | 70.11 → 96.92 | 371 → 366 | 76 → 74 | 5.22 |
| 14 busy | hub | 1 | 0.354 | 37.92 → 38.29 | 9.57 → 9.75 | 244 → 241 | 50 → 49 | 305.02 |
| 14 busy | hold | 1 | 0.115 | 36.55 → 36.65 | 3.32 → 3.32 | 224 → 223 | 19 → 18 | 198.56 |
| 14 busy | node | 2 | 3.331 | 75.76 → 83.31 | 69.49 → 98.62 | 372 → 366 | 78 → 74 | 5.22 |
| 14 busy | hub | 2 | 0.372 | 38.31 → 21.78 | 10.52 → 10.50 | 248 → 244 | 51 → 50 | 314.59 |
| 14 busy | hold | 2 | 0.161 | 35.23 → 21.14 | 3.14 → 3.16 | 224 → 223 | 19 → 18 | 196.73 |
| 14 window | node | 1 | 1.615 | 75.26 → 76.84 | 68.84 → 70.09 | 372 → 367 | 78 → 75 | 5.16 |
| 14 window | hub | 1 | 0.549 | 44.29 → 44.55 | 14.52 → 14.62 | 254 → 250 | 50 → 49 | 292.80 |
| 14 window | hold | 1 | 0.143 | 36.57 → 36.66 | 3.33 → 3.32 | 225 → 223 | 18 → 18 | 197.95 |
| 14 window | node | 2 | 2.252 | 71.62 → 28.23 | 69.90 → 70.48 | 372 → 367 | 76 → 73 | 5.29 |
| 14 window | hub | 2 | 0.664 | 41.92 → 23.96 | 15.13 → 15.09 | 255 → 251 | 50 → 48 | 341.69 |
| 14 window | hold | 2 | 0.182 | 30.33 → 13.59 | 3.16 → 3.10 | 225 → 223 | 18 → 16 | 198.15 |

**Memory and counts.** The largest zero-agent working set was 42.95 MiB, under 50. Relative to the matching
zero-agent peak, the largest sampled node working set at 40 idle terminals added about 2.25 MiB per terminal.
At 14 busy terminals the peak was 116.46 MiB, about 5.25 MiB extra per terminal, within the 10 MiB budget.
Busy node private bytes rose by 26.81 and 29.13 MiB as output accumulated. The first run fell back from its peak
before the end. Ten minutes cannot establish a leak. Working sets fell sharply across several processes in the
second pass even where private bytes held steady. No process in the table finished with more handles or threads
than it started with. The hub stayed below 45 MiB here. This single-node run does not exercise its 100-node target.

**Where to look.** At 40 idle terminals, two samples of threads present at both ends of a roughly six-minute
interval attributed 23% and 20% of those threads' CPU time to the per-agent Mesh listeners, 18% and 20% to
supervision, 16% and 18% to Git and 19% and 16% to terminal actors. Short-lived threads are outside that count.
At 14 idle terminals Git led both samples (24% and 22%).

**Holder traffic (F517981).** From 14 to 40 agents the holder wrote about 8.2 times as many bytes per minute
in both passes. Each terminal's periodic `AgentLink::exit_status` used to ask the holder for the entire agent list.
That exchange grows with the square of the number of agents.

#### Sharing simultaneous exit checks (F517981)

After one quiet second, held terminals wake on a common second boundary. A worker takes the pending checks for
one holder connection before requesting its list. A check arriving after that point gets a fresh list, even if an
agent name was reused. No answer is cached for another check. Output restores the full quiet period. The longest
scheduled interval remains one second and an actor still waits at most 50 ms for an outstanding reply.

One pair per count on each machine, release builds at `56a1a14d6` before and after the change. Fresh homes and
the idle workload above, 20 seconds to settle followed by 120 seconds of CPU measurement. Each CPU percentage
uses one logical CPU as 100%. The last column uses decimal kB. Compare rates within each system.

| Machine | Terminals | Node CPU % | Holder CPU % | Holder writes kB/min |
| --- | ---: | ---: | ---: | ---: |
| WHITE, Windows | 1 | 1.850 → 1.667 | 0.039 → 0.052 | 1.49 → 1.50 |
| WHITE, Windows | 14 | 2.292 → 1.979 | 0.247 → 0.117 | 198.29 → 32.96 |
| WHITE, Windows | 40 | 4.323 → 3.024 | 0.521 → 0.339 | 1619.31 → 160.34 |
| gmktec, Linux | 1 | 0.892 → 0.883 | 0.125 → 0.108 | 1.50 → 1.50 |
| gmktec, Linux | 14 | 1.900 → 1.700 | 0.225 → 0.167 | 198.49 → 28.56 |
| gmktec, Linux | 40 | 3.600 → 2.933 | 0.558 → 0.283 | 1629.95 → 214.20 |

Windows uses the process write counter above. On Linux the holder's `wchar` stayed at zero. Separate 20-second
samples after settling counted bytes returned by `sendmsg` and `sendto` on the test holder. At 40 terminals the
send count fell from 799 to 105 in those 20 seconds. Scheduling and instrumentation affect how many checks coincide.
**At 40 idle terminals the node still uses about 3% of one CPU on both systems, over the 1% target.**

To check for stalls when the timers coincide, a separate pair on WHITE kept 39 terminals quiet while the 40th
answered Enter with a numbered marker for 120 seconds. From keydown to the animation frame after the matching
marker appeared in headless Chromium, 903 samples before and 914 after gave p50 42.5 → 41.9 ms, p95 57.8 → 53.0 ms,
p99 75.2 → 71.6 ms and maximum 115.5 → 95.5 ms. This route includes the loopback hub, fake agent and browser
rendering. The 16 ms direct-path budget needs its own measurement.

#### Waiting for a Mesh connection on Windows (t-13314)

On WHITE at `ccdb9f8dc`, 40 idle agents made about 398 accept attempts per second. In two instrumented
release runs the per-agent listener loops used 22.86% and 22.15% of node cycles, including 18.97% and 18.36%
in the timed wait and wake. These are inclusive thread cycle deltas divided by process cycles over the
last 120 seconds of each 150-second sample. Selected scopes covered about 82% of node cycles.

The Windows listener now waits for either a named pipe connection or a manual-reset stop event. With no
connections it has a five-second fallback. With connections open it still checks for finished workers every
100 ms. A timeout keeps the pending connection in place. Stopping wakes the listener before joining it.
Linux and macOS [wait the same way](#waiting-for-a-mesh-connection-on-linux-and-macos-t-13368) since t-13368.

In four separate release runs without those counters, 40 idle fake agents on WHITE settled for 20 seconds
before each 120-second sample. Node CPU as a percentage of one core, in run order, was **3.426 before, 2.554 after, 2.631 after, 3.349 before**.
That saves about 0.795 percentage points on average. The node remains over the 1% target.

A separate **debug** fixture used 40 local Mesh endpoints. The first connection, initialization, message and
reply after one idle minute took 38.305 → 4.031 ms (one observation per build). Both builds delivered all
400 messages. The table shows milliseconds. Stopping followed a 10 ms pause after each registration.

| Operation | Count | p50 before → after | p95 before → after | p99 before → after |
| --- | ---: | ---: | ---: | ---: |
| New connection through reply | 100 | 83.213 → 0.910 | 96.992 → 1.518 | 100.657 → 2.996 |
| Message on an open connection | 300 | 0.200 → 0.202 | 0.321 → 0.366 | 0.407 → 0.596 |

The open-connection tail rose in this sample. Stop time fell from 90.880 to 0.559 ms at p50, 92.052 to
1.012 ms at p95 and 97.418 to 1.958 ms at maximum. Process handle counts before and after 200 start/stop
cycles were 123 → 123 in the original build and 119 → 119 with the change.

#### Waiting for a Mesh connection on Linux and macOS (t-13368)

Each agent's listener asked for a client every 100 ms. It now waits in one `poll` for a client or its stop, a pipe that costs
**two descriptors for each agent**. It looks again every five seconds, also with connections open: one that ends gives its own
handle back. Without a descriptor for the pipe it asks every 100 ms as before.

Measured on gmktec, Linux only. A was `d9b213196`, B the change on it. Release builds, a node with a loopback hub and no window,
20 seconds to settle, 120 seconds each, in the order A B B A. Percentages of one core:

| 40 agents | What | A | B | B | A | Mean A → B |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| No Mesh connection | node | 2.883 | 1.783 | 1.733 | 2.858 | 2.871 → 1.758 |
| No Mesh connection | its listeners | 1.075 | under 0.02 | under 0.02 | 1.033 | 1.054 → under 0.02 |
| One connection each | node | 3.699 | 3.149 | 3.191 | 3.783 | 3.741 → 3.170 |
| One connection each | its listeners | 1.058 | 0.450 | 0.450 | 1.066 | 1.062 → 0.450 |

An agent whose tool has the Mesh server configured keeps a connection open, so the second pair is the usual case for coding
agents. There the listeners still woke ten times a second in B, to look for connections that had ended. Since then a connection gives
its own handle back and the listeners sleep there too: measured again on 2026-12-23 (40 agents with one connection each, 60 seconds,
A, B and the new build side by side on a busy machine, twice), the listeners took 0.97 and 1.08 in A, 0.23 and 0.22 in B and under
0.02 in the new build. Its other parts are not comparable, the build had newer changes too. The connections themselves (0.66 in the
table's runs, 0.57 to 0.65 here) still woke ten times a second then; a quiet one no longer does. The node stays over the 1% target in every case.

A separate **debug** fixture registered quiet endpoints in one process, A then B, without other work. Milliseconds, 100 of each:

| Operation | Endpoints | p50 A → B | p95 A → B | Maximum A → B |
| --- | ---: | ---: | ---: | ---: |
| New connection through reply | 1 | 51.742 → 0.556 | 95.502 → 0.827 | 100.580 → 9.642 |
| New connection through reply | 14 | 52.855 → 0.588 | 96.685 → 0.840 | 100.518 → 1.023 |
| New connection through reply | 40 | 52.218 → 0.587 | 94.215 → 0.793 | 99.550 → 1.021 |
| Stop | 1 | 50.466 → 0.335 | 94.435 → 0.458 | 99.392 → 3.365 |
| Stop | 14 | 50.325 → 0.369 | 94.374 → 0.530 | 100.544 → 0.724 |
| Stop | 40 | 50.390 → 0.438 | 94.594 → 0.653 | 99.549 → 0.913 |

The first connection after a quiet minute was one observation per case: 59.8 → 8.8 ms with 1 endpoint, 52.6 → 0.8 with 14 and
35.9 → 1.0 with 40. The descriptor count was the same before and after
100 starts and stops.

#### Agents that wait for messages (t-13368)

A connection with nothing open sleeps up to five seconds on Linux and macOS. One whose agent stood in `inbox_wait` still looked every
100 ms. It now sleeps until something wakes it: whatever puts a message in the inbox (all of it goes through one function of the
broker), a person's input, another request, the call's end or the agent's. The change comes first, then the wake, then the look. A look
a second stays as a net. The handle costs **two descriptors for each connection that has waited** on Linux and macOS and one event on
Windows; without it, with another call open (but an `ask`, [since t-19198](#other-waits-t-19198)), or in a host-mode run, the connection
looks every 100 ms as before.

Measured on gmktec, Linux only. A was `dfa45df57` with t-13637, B the change on it. Release builds, a node without a hub, 40 fake
agents that all wait, 12 seconds to settle, 45 seconds each, in the order B A A B. Percentages of one core:

| What | B | A | A | B | Mean A → B |
| --- | ---: | ---: | ---: | ---: | ---: |
| Node | 1.166 | 1.946 | 1.917 | 1.177 | 1.932 → 1.172 |
| The 40 connections | 0.106 | 0.899 | 0.886 | 0.106 | 0.893 → 0.106 |
| Their wakes a second | 40 | 418 | 414 | 41 | 416 → 41 |

With the same agents idle instead of waiting, B's node took 1.090, so the node stays just over the 1% target either way.

| Milliseconds | Count A, B | p50 A → B | p95 A → B | Maximum A → B |
| --- | ---: | ---: | ---: | ---: |
| Message sent → the waiting agent has it | 308, 309 | 49.7 → 0.3 | 100.8 → 0.5 | 104.9 → 0.5 |
| `agora agent prompt` started → the wait ends | 30, 30 | 79.8 → 3.4 | 102.6 → 4.1 | 106.9 → 4.3 |

The node had 449 → 529 descriptors open with 40 waiting agents and 1,309 with 100 in B; it asks for a limit of 10,240.

#### Other waits (t-19198)

Three more waits sleep the same way, each still with a look a second as a net:

- **An open `ask`.** Its answer comes into the asker's inbox too, so it has the same wake. One that ends without mail is seen at the next
  look.
- **A run that stands by in its `Stop` hook.** It is looked at once a second, as before; a person's input, a newer stand, the hook going
  away and the agent's end wake it in between.
- **A permission hook that waits for the person.** The answer and every other end of its question wake it. Only a card that went without
  its question being closed is seen at the next look.

A stand costs the same handle as a waiting connection, a question one of its own. Without one they look every 100 ms as before.

Measured on macOS 27.2.1 (Apple silicon), debug test build, one process with the Mesh server and 10 agents that all wait, 8 seconds to
settle, 30 seconds each, two runs each; B was built and run after A. With the 10 agents connected and nothing open it was 6.4 wake-ups a second in both.

| 10 agents | Wake-ups a second A → B | CPU of one core A → B |
| --- | ---: | ---: |
| `ask` | 102.7 → 14.4 | 0.46 → 0.06 |
| Standing by in `Stop` | 100.3 → 14.4 | 0.28 → 0.03 |
| Permission hook | 100.4 → 14.4 | 0.33 → 0.03 |

What is left is the one look a second of each. Linux and Windows are not measured.

#### Structured agents and the waits that are left (t-19509)

Only a terminal agent's connection slept: one of a structured agent looked every 100 ms, also with nothing open. It now sleeps the same way.
Measured on macOS 27.2.1 (Apple silicon), release build without link-time optimisation, hub, node and keeper in an own home, 8 quiet fake
structured agents, 80 seconds to settle, 50 seconds, one run each; each agent's connection stands in `inbox_wait`.

| The node with 8 structured agents | Wake-ups a second | CPU of one core |
| --- | ---: | ---: |
| No connection | 54.4 and 54.5 | 0.61 and 0.65 |
| 8 connections, before | 133.0 | 0.83 |
| 8 connections, now | 62.5 | 0.65 |

The waits that still look every 100 ms, as the table above (debug test build, 10 agents, two stretches of 20 seconds):

| 10 agents | Wake-ups a second | CPU of one core |
| --- | ---: | ---: |
| Nothing open | 6.4 | 0.03 |
| `agent_wait` | 102.3 to 102.9 | 0.37 to 0.38 |
| `agent_output` from another machine | 102.4 to 102.9 | 0.31 to 0.32 |
| A host-mode run's connection | 102.4 to 102.9 | 0.29 to 0.30 |
| A version 3 host's held prompt | 104.5 to 104.9 | 0.21 |

`agent_wait` there asks a stand-in. In the node each look lists its agents: ten such looks at once, release build, took the node from 0.54% to
1.00% of a core with 8 agents and from 1.63% to 2.73% with 40. A job's wait was not measured; it goes through the same loop.

#### What does Agora cost on a Mac laptop while nothing happens? (t-13731, 2026-12-23)

Release builds of `0e21d0b38` on macOS 27.2.1 (Apple silicon, 10 cores, on mains power), in an own home. Hub, node and keeper ran on the same
machine, with quiet test agents in one clean repository. Read from `proc_pid_rusage`, which needs no extra right: CPU in percent of one
core, wake-ups (interrupts that ended a wait) a second, bytes written a second. Each figure is the mean of two stretches of 90 or 120
seconds after 30 to 60 seconds of rest. Supervisors and the agents' `agora mesh stdio` programs used 0.0 in every state.

| State | Node CPU | Node's git and other helpers | Node wake-ups | Keeper CPU / wake-ups | Hub CPU / wake-ups | Hub to disk |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| No agent | 0.46 | none | 193 | not running | 0.24 / 51 | under 0.7 KB |
| 8 quiet agents | 0.91 | 0.53 | 207 | 0.12 / 42 | 0.25 / 51 | 3.5 to 7.5 KB |
| 8 agents that wait in `inbox_wait` | 1.10 | not read | 286 | 0.12 / 42 | 0.24 / 51 | 3.5 to 3.8 KB |
| 8 quiet agents, a window in front | 0.97 | 0.50 | 207 | 0.13 / 42 | 0.41 / 90 | 4.9 to 8.5 KB |
| The same, the window told it is hidden | 0.97 | 0.54 | 207 | 0.13 / 42 | 0.41 / 90 | 2.5 to 5.3 KB |
| 8 quiet agents, hub gone for 1 to 5 minutes | 1.27 | 0.53 | 197 | 0.12 / 42 | not running | not running |

The browser of that window (Chrome without a screen) used 0.34 to 0.47 % in front and 0.16 to 0.23 % hidden, with 4 to 6 wake-ups.

**Largest cause, fixed.** Seven threads slept in steps of 100 ms only to see whether the node is stopping: the watches for held work, ports,
browsers, trusted devices and previews, the resume for mail (`daemon/node.rs`, `daemon/workers.rs`) and the certificate timer
(`link_renewal.rs`). Each now rests for its whole period (`daemon::rest`), and the stop wakes it. In the order after, before, after:

| State | | CPU | Wake-ups |
| --- | --- | ---: | ---: |
| No agent | before | 0.43 | 183 |
| | after | 0.34 | 121 |
| 8 quiet agents | before | 0.88 | 207 |
| | after | 0.80 | 145 |

**What the hub writes** with 8 quiet agents, over 300 s: 7.5 KB a second to disk, of which it writes 4.0 itself; the rest may be the file
system's share, which is not proven. It stored 48 events, 40 of them an agent's use of the machine, said again once a minute. Each was its own
commit of four pages: 198 frames in the write-ahead log for about 3 KB of events, and 14 checkpoints. No other file of the hub changed.

**Events that wait together share a commit.** What a node's link holds at once (at most 16 events, 64 KB) was already handed to the store in
one piece, but stored one commit at a time. Kinds after which the hub does nothing but store and show (`event_run.rs` `quiet`) now go in
one. It never waits for more. Release build, a database on disk, ordinary sizes, microseconds:

| | 1 event | 8 at once | 16 at once |
| --- | ---: | ---: | ---: |
| Store and show, before: p50 / p99 | 22 / 41 | 185 / 1,090 | 371 / 1,300 |
| after | 22 / 40 | 28 / 63 | 44 / 79 |
| From the machine's send over loopback TCP to the window's queue, before | 39 / 116 | 231 / 1,150 | 445 / 1,397 |
| after, two runs | 42 / 160, 39 / 122 | 76 / 128, 78 / 313 | 93 / 1,145, 92 / 1,168 |
| Events a second, before | 35,700 | 36,100 | 36,200 |
| after | 35,900 | 195,700 | 284,000 |

Two machines at once: 35,000 events a second before, 333,000 after. The longest single hold of the hub's lock was 1.2 to 1.6 ms before and 1.3
to 2.0 after, the longest wait for it 2.4 to 9.6 and 1.3 to 4.0 (three runs each). With 45 ms added to each commit, 16 events took 727 ms before and
45 after. On the idle hub above, 48 events in 300 s: write-ahead log frames 0.67 to 0.23 a second, bytes to disk 7.5 to 4.3 KB a second (one run each).

**What is left**, by CPU per thread with no agent (before the change): the link to the hub 0.11 %, the supervision loop 0.08, the inbox writer
0.03, the control socket 0.02. They and the smaller ones are in the [follow-ups](../backlog/follow-ups.md).

**Proposed budget** for a laptop, next to the 1 % for 50 terminals: with no agent, node and hub together at most 0.3 % of one core and 50
wake-ups a second. They used 0.58 % and 172 that day, and use 0.31 % and 50 since [the two links sleep](#the-two-links-sleep-t-19067-2027-01-01).

Not tried: the lid closed, sleep and wake, a window in a real background tab, battery power, the hub gone for longer than five minutes (the
node then dials every 30 seconds instead of every 1.5), and the waiting agents after t-13368.

#### Which threads wake an idle Agora? (t-13895, 2026-12-23)

macOS 27.2.1, debug builds, an own home with hub, node, keeper and 8 quiet agents that each hold a Mesh connection, 20 seconds after 15 of
rest, before and after side by side, one run each. "Looks" counts per thread how often its CPU time moved between two readings 6 ms apart: a
lower bound, as two wake-ups between readings count once. The system's own count for the whole process is higher. Threads under one look a second
are left out: together 2 in the hub and 2 in the node.

| Thread | Looks a second | Why it wakes | Could it sleep on an event? | Risk |
| --- | ---: | --- | --- | --- |
| node `agora-uplink` | 42 | 50 ms: a new event to send, activity and clone lines, link silence, stop | **Done** ([t-19067](#the-two-links-sleep-t-19067-2027-01-01)): each of them wakes it, with one look a second below that | |
| hub `tokio-rt-worker` | 40 to 47 | 50 ms for each machine's link: acknowledges what is stored, paced lines, silence | **Done** (t-19067): only while an acknowledgement or a line waits | |
| keeper `main` | 21 | 50 ms: a stop, an ended agent, a new node | **Done** (t-19229): every 250 ms while its node is connected and nothing starts, ends or is handed over; a request wakes it at once | |
| node `agora-mesh-inboxes` | 18 | 50 ms: new inbox items to keep on disk | Yes: a signal from the broker when an ordinary item or a read mark changes | Medium: a missed signal loses mail at a crash |
| node `agora-supervise` | 11 | 100 ms: ended processes, deadlines, detection | Partly, see [what wakes supervision](#what-wakes-supervision-on-linux-t-13360) | High: detection |
| node `agora-git` | 10 → 0.7, 0.2 without an agent | 100 ms: a flag that an agent started, a commit hook's mark; Git itself every 5 s | **Done** (t-13912): the start wakes it; the mark, where it is turned on, is still read once a second | |
| node `agora-control` | 10 → 0 | 100 ms: the stop, beside the connection it waits for | **Done** (t-13912): the listener's stop signal, as the Mesh listeners have | |
| node `agora-terminal`, 8 of them | 9 | 1 s each: whether its agent ended | One question for all was measured and left out (t-19404): little gained | High: terminal path |
| node `agora-stop-watch` | 9 → 0.2 | 100 ms: the flag the signal handler sets | **Done**: the handler writes to a pipe | |
| hub `main` | 11 → 1 | the same | **Done** | |
| node `agora-workspaces` | 9 → under 0.1 | 100 ms: a flag that a start had no room | **Done**: whoever sets it wakes the thread | |
| hub `agora-checkpoint` | 4 | 250 ms: whether the write-ahead log grew | Yes: a signal after a commit | Medium: write path |
| node `agora-terminal-chat` | 4 → 0.3 | 250 ms, also when nobody follows a chat | **Done** (t-13917): a look every 5 s while nobody does; opening a chat wakes it | |
| node `tokio-rt-worker` | 3 | 500 ms: the agents' activity lines | Not looked into | |

The whole process, wake-ups a second by the system's count, before → after:

| | Node | Hub | Keeper |
| --- | ---: | ---: | ---: |
| 8 quiet agents | 185 → 162 | 69 → 56 | 53 → 53 |

The keeper alone since t-19229 (2027-01-01, the same Mac, 8 quiet agents, two runs of 60 s, the system's count): 42.7 and 42.4 wake-ups a
second before, 10.8 and 10.6 after.

Structured agents in the keeper (t-19402, 2027-01-01, the same Mac, release builds, fake agents, 40 s after 75 s of quiet, the system's count,
one run each). Their reader asked the keeper every 40 ms for ever; after a minute in which neither side wrote it asks every 250 ms:

| Quiet structured agents | Node before → after | Keeper before → after |
| ---: | ---: | ---: |
| 1 | 87 → 52 | 21 → 11 |
| 8 | 424 → 141 | 174 → 32 |

From a prompt to the first line of its answer, by the node's own times, 8 agents, 64 prompts a side after a quiet time and 64 at once after
another: median 24 and 24 ms before, 4 and 4 after, as a line written to an agent lets its reader look at once; mean 25 and 26 before, 15 and 9
after. The longest are not shorter: 49 and 119 ms before, 121 and 116 after, and 9 of the 128 took 89 ms or more after, 2 before. Traced on
2027-01-02 (the tree of round 101, release without LTO, 8 agents, 48 prompts in each cell), with a fake agent that reads each line a fixed
time late: sending the prompt wakes the supervision, and the next pass an agent's output asks for comes 100 ms after that one at the earliest
(`notify_paced`). An answer that falls into this time waits for it:

| Each line read late by | Median, 100 ms between passes | Median, 10 ms (a trial build) |
| ---: | ---: | ---: |
| 0 ms | 4 ms | 4 ms |
| 5 ms | 120 ms | 23 ms |
| 15 ms | 120 ms | 34 ms |
| 40 ms | 118 ms | 90 ms |
| 150 ms | 178 ms | 178 ms |

The pause stays: it keeps an agent that streams from driving the node, and an agent that takes longer than 100 ms to answer never meets it.
The 9 answers themselves were not seen again: of 1,088 prompts at 100 ms without the delay one took 110 ms, of 1,088 at 10 ms none.

The bridge of a structured agent that speaks ACP (`agora acp-bridge`, one process for each such agent) looked every 50 ms for what is due by
time. Since t-19512 it sleeps until the nearest of these: joined text (150 ms), an answer whose delivery is given up (5 s), the look at a
running turn's silence (1 s); a line from either side wakes it at once. 2027-01-02, the same Mac, release builds, fake agents, the bridge
alone, 12 s in each state, the system's count, one run each:

| One bridge, before → after | Wake-ups a second | Percent of a core |
| --- | ---: | ---: |
| quiet, no turn | 17.6 → 0.3 | 0.037 → 0.001 |
| a turn in which the agent says nothing | 17.6 → 0.9 | 0.038 → 0.005 |
| a turn while a tool runs | 17.6 → 0.9 | 0.036 → 0.003 |
| a turn while the person is asked something | 17.5 → 0.9 | 0.035 → 0.003 |
| text comes every 50 ms | 10.6 → 5.9 | 0.166 → 0.162 |

Every state is measured, not only the quiet one: a first version of this change took a whole core while a tool ran or a question waited, as its
next look was always due at once. So the wait also has a shortest length, 5 ms. Beside a whole node, eight quiet ones together: 141 → 1.6.

Without an agent the node had 157, the hub 69, before the change. Supervisors: 0.0. On Windows the stop watches still look every 100 ms.

With the Git watch and the control socket asleep too (t-13912, the same way, one run each, side by side with a build that has the change above):
the node 157 → 131 with 8 quiet agents and 133 → 108 with none; hub and keeper as before. With the terminal chats asleep as well (t-13917), a later pair:
160 → 135 for the three together, of which the chats' thread is 4 → 0.3.

**Before the inbox writer and the two links might sleep on an event**, a benchmark of the event path has to say what their 50 ms are worth, before
and after, on Linux, macOS and Windows, with 0, 8 and 40 agents:

- *The delay of one event*: from its record on the node to its commit on the hub, to a window, and until the node has the acknowledgement (p50,
  p99, longest), for a single event after a minute of silence and at 1, 100 and 1,000 a second. The single one shows a lost wake: with a timer
  that remains as a net it arrives, but late.
- *Events per commit*: the 50 ms also gather events. A wake for each could make each a batch and a commit of its own, so count the hub's commits,
  bytes written and processor time per 1,000 events. A wake that waits a few milliseconds for more is one of the variants to measure.
- *The keystroke*: key to echo through the hub while events flood the same link, as in
  [key-to-echo under flooding panes](#key-to-echo-under-flooding-panes-t-5963-2026-12-11). Input outranks output.
- *What a crash loses*: kill the node at random moments after a message was accepted and count the ones missing from `inboxes/` at the next start.
  Today that window is the writer's 50 ms and its write; no variant may make it longer. Kill the hub in the same way between commit and
  acknowledgement: nothing lost, nothing stored twice.
- *The clocks that hang on the short wait*: the ping, the link's silence, the paced activity and clone lines, the updater's lines, the standby's
  position an acknowledgement waits for, and the check for a computer that slept, which today takes a turn longer than expected as the sign. Each
  source needs a test that is red when only its own wake is missing.
- *The gain*: wake-ups a second, in the way of the table above, and for the hub with 1 and with 10 machines, as its part grows with them.

The delay of input and what a crash loses are limits, not something to trade for the gain: a variant that makes either worse is out.

**Baseline of today's 50 ms on Linux (t-16250, 2026-12-28).** blackview, **release** build of `ba6699a67`, quiet window (no other
`cargo`/`rustc`/`vitest`/`playwright`; load fell from 4.52 right after the compile to 1.12 at the end),
`crates/agora/tests/event_path_bench.rs` (`cargo test --release -p agora --test event_path_bench -- --ignored --nocapture --test-threads=1`,
169.47 s total, 1 s silence between the 10 single events; full 60 s silence and 1,000-event delay bursts are behind `EP_LONG=1`). In-process
hub + node + real loopback TLS WebSocket window on a throw-away home.

Delays come from a separate pass with 0.2 ms hub/ack pollers (`d=`). `WAL commits`, `WAL bytes/1k` and `Net CPU ms/1k` come from a separate
pass with no pollers running (`c=`), after `PRAGMA wal_checkpoint(TRUNCATE)` from a second SQLite connection before each burst: `WAL commits`
counts frames in `hub.db-wal` whose `db_size_after_commit` field is non-zero (exact), `WAL bytes/1k` is the resulting `hub.db-wal` length per
1,000 events, and `Net CPU ms/1k` uses `agora_platform::process_cpu_usec` minus `Idle CPU × elapsed`, where `Idle CPU` is measured over 10 s
with no pollers and no emitted events. The error beside `Net CPU ms/1k` is one 10 ms Linux clock tick on the burst plus one tick on the 10 s
idle baseline scaled by `elapsed`. Single events and `1/s` show `-` for net CPU. An earlier run right after a compile (load 4.91) had one
791.9 ms single-event ack outlier at 0 agents; here all 30 single events stayed under 122 ms.

| Agents | Scenario | Hub commit ms (p50/p99/max) | Window ms (p50/p99/max) | Ack ms (p50/p99/max) | WAL commits (ev/commit) | WAL bytes/1k | Net CPU ms/1k | Idle CPU | Load 1m |
| ---: | --- | --- | --- | --- | --- | ---: | ---: | ---: | ---: |
| 0 | single x10 (1s quiet) | 8.4 / 39.4 / 39.4 | 20.9 / 47.6 / 47.6 | 85.7 / 107.4 / 107.4 | 1 (1.00) | 16512000 | - | 7.0 ms/s | 4.52 |
| 0 | 1/s (d=5, c=5) | 34.3 / 38.3 / 38.3 | 38.4 / 48.0 / 48.0 | 95.2 / 104.5 / 104.5 | 5 (1.00) | 16486400 | - | 7.0 ms/s | 3.82 |
| 0 | 100/s (d=200, c=2000) | 26.4 / 51.3 / 51.5 | 37.8 / 66.9 / 70.9 | 208.1 / 607.1 / 617.1 | 228 (8.77) | 2062076 | 234.8 ± 15.0 | 7.0 ms/s | 3.31 |
| 0 | 1000/s (d=200, c=2000) | 25.2 / 56.8 / 58.4 | 39.3 / 65.6 / 67.6 | 84.4 / 116.4 / 118.4 | 194 (10.31) | 2070316 | 67.7 ± 6.0 | 7.0 ms/s | 2.86 |
| 8 | single x10 (1s quiet) | 7.5 / 48.2 / 48.2 | 15.6 / 51.4 / 51.4 | 72.1 / 113.0 / 113.0 | 1 (1.00) | 16512000 | - | 13.0 ms/s | 2.38 |
| 8 | 1/s (d=5, c=5) | 35.8 / 43.1 / 43.1 | 42.7 / 54.2 / 54.2 | 97.0 / 111.8 / 111.8 | 5 (1.00) | 16486400 | - | 13.0 ms/s | 2.02 |
| 8 | 100/s (d=200, c=2000) | 26.7 / 51.8 / 54.9 | 37.1 / 67.7 / 69.5 | 157.1 / 648.6 / 668.7 | 229 (8.73) | 2070316 | 189.4 ± 15.0 | 13.0 ms/s | 2.02 |
| 8 | 1000/s (d=200, c=2000) | 26.3 / 50.9 / 51.9 | 37.9 / 71.4 / 73.4 | 75.9 / 121.1 / 123.1 | 193 (10.36) | 2072376 | 66.4 ± 6.0 | 13.0 ms/s | 1.71 |
| 40 | single x10 (1s quiet) | 7.1 / 50.4 / 50.4 | 15.2 / 69.7 / 69.7 | 71.7 / 121.6 / 121.6 | 1 (1.00) | 16512000 | - | 20.0 ms/s | 1.65 |
| 40 | 1/s (d=5, c=5) | 26.3 / 48.1 / 48.1 | 40.5 / 62.2 / 62.2 | 85.0 / 114.1 / 114.1 | 5 (1.00) | 18134400 | - | 20.0 ms/s | 1.47 |
| 40 | 100/s (d=200, c=2000) | 26.4 / 50.7 / 51.2 | 37.1 / 68.0 / 72.4 | 106.3 / 311.5 / 323.8 | 229 (8.73) | 2066196 | 194.3 ± 15.0 | 20.0 ms/s | 1.24 |
| 40 | 1000/s (d=200, c=2000) | 25.4 / 51.1 / 51.4 | 36.8 / 70.7 / 72.7 | 77.1 / 111.0 / 112.1 | 191 (10.47) | 2064136 | 68.8 ± 6.1 | 20.0 ms/s | 1.12 |

At 1,000/s all three agent counts agree within their error band (66.4–68.8 ± 6.0 ms/1k). At 100/s, 8 and 40 agents agree (189.4 and
194.3 ± 15.0 ms/1k); 0 agents ran at load 3.31 right after the release compile (234.8 ± 15.0 ms/1k).

Why acknowledgements take ~150–190 ms (up to 690 ms) at 100/s but only ~79–86 ms (max 121 ms) at 1,000/s: the hub sends `EVENT_ACK` when
`idle || since_ack >= ACK_BATCH` (`crates/agora-hub/src/server/node.rs:1314`), with `ACK_IDLE = 50 ms` and `ACK_BATCH = 64`
(`crates/agora-hub/src/server/mod.rs:108,110`). At 100/s, events and pings keep arriving before `ACK_IDLE` expires, so the link is not idle and
the hub waits for 64 events (~640 ms); at 1,000/s, 64 events arrive in ~64 ms.

##### The two links sleep (t-19067, 2027-01-01)

The hub's side of a link takes its 50 ms turns only while an acknowledgement waits; else it sleeps until a frame, a command, the next paced
line or the machine's silence. The node's side is woken by what it has to say: a recorded event, a clone's or an updater's line, its stop. An
event after a silence leaves at once. One that comes within 50 ms of the last batch gathers with others until those are over, so a stream keeps its
batches and its commits. Below the wakes the node still looks once a second, and for two seconds after a key it keeps the 50 ms turns.

Release builds on macOS 27.2.1 (10 cores), before (`b9e7b98c1`) and after. Idle, side by side, the mean of two stretches of 90 s:

| | Hub wake-ups | Node wake-ups | Both together | CPU, both |
| --- | ---: | ---: | ---: | ---: |
| No agent | 62.5 → 11.3 | 58.7 → 38.7 | 121 → 50 | 0.46 → 0.31 % |
| 8 quiet agents | 62.5 → 11.2 | 70.8 → 51.5 | 133 → 63 | 0.73 → 0.59 % |

The benchmark below, in the order before, after, after, before (milliseconds; the two runs of each):

| Agents, scenario | | To the hub's commit, p50 | Longest | To the acknowledgement, p50 | Events a commit |
| --- | --- | ---: | ---: | ---: | ---: |
| 8, one after 1 s of silence | before | 21.6, 11.4 | 53.0, 51.7 | 83.9, 71.9 | 1 |
| | after | 1.1, 1.0 | 1.3, 1.2 | 62.3, 62.0 | 1 |
| 8, 100 a second | before | 25.7, 27.1 | 52.8, 52.3 | 107.1, 115.9 | 8.89, 8.81 |
| | after | 25.4, 27.1 | 52.6, 51.7 | 136.5, 116.2 | 8.85, 8.85 |
| 8, 1,000 a second | before | 26.5, 25.3 | 53.5, 52.3 | 79.7, 58.0 | 10.99, 11.43 |
| | after | 27.5, 27.8 | 52.3, 51.7 | 70.3, 83.3 | 10.70, 10.93 |

A key typed in a window, through the hub, until the terminal's echo is back, while the same link carries events (300 keys each, the same order):

| Events a second | Before: p50, p99 | After: p50, p99 |
| ---: | ---: | ---: |
| 0 | 0.85, 2.01 and 0.84, 2.04 ms | 0.83, 1.86 and 0.79, 1.80 ms |
| 100 | 0.75, 1.14 and 0.76, 1.20 ms | 0.77, 1.20 and 0.65, 0.97 ms |
| 1,000 | 0.75, 2.10 and 0.76, 2.55 ms | 0.65, 1.60 and 0.67, 1.52 ms |

The longest single echo was 3.5 ms before and 4.5 ms after, the latter with no events at all.

With none and with 40 agents it is the same picture, and processor time for 1,000 events stays within the runs' spread. A node stopped for 12 s drops
its old link 2 to 3 ms after it goes on, as before. After a real sleep of the computer, which was not tried, it may take up to the second of that last look,
as the timer sleeps too.

**The same benchmark on Linux** (agent-69 on gmktec, 2027-01-01, release builds on main `1a3009dd8`, without and with this change; the same order.
The machine was not empty: docker, a monitor and a terminal ran, and the 1-minute load stood between 0.7 and 2.5). Milliseconds, the two runs of each:

| 8 agents, scenario | | To the hub's commit, p50 | Longest | To the acknowledgement, p50 | Events a commit |
| --- | --- | ---: | ---: | ---: | ---: |
| One after 1 s of silence | before | 38.1, 43.9 | 49.4, 49.2 | 113.3, 115.9 | 1 |
| | after | 0.5, 0.6 | 0.8, 0.7 | 77.3, 78.0 | 1 |
| 100 a second | before | 26.1, 26.5 | 51.8, 51.8 | 151.2, 175.7 | 8.66, 8.66 |
| | after | 26.2, 26.4 | 51.0, 51.1 | 291.4, 148.4 | 8.73, 8.66 |
| 1,000 a second | before | 27.5, 27.3 | 51.5, 51.8 | 87.6, 74.5 | 10.36, 10.36 |
| | after | 27.4, 27.4 | 51.3, 51.3 | 87.6, 81.8 | 10.47, 10.47 |

The single event is in a window after 10.6 and 12.6 ms instead of 44.4 and 50.3.

| Events a second | Echo of a key before: p50, p99 | After: p50, p99 |
| ---: | ---: | ---: |
| 0 | 0.54, 1.01 and 0.68, 1.25 ms | 0.68, 1.38 and 0.68, 1.29 ms |
| 100 | 0.82, 2.13 and 0.82, 1.47 ms | 0.83, 5.42 and 0.82, 1.06 ms |
| 1,000 | 1.38, 29.78 and 1.38, 10.09 ms | 1.39, 9.93 and 1.37, 10.13 ms |

The longest echoes, 30 to 51 ms under events, came on both sides. **Idle processor time did not clearly fall there**: 5, 5 → 4, 4 ms a second with no
agent, 12, 13 → 11, 12 with 8 and 14, 18 → 15, 16 with 40. Wake-ups were not counted on Linux.

**On Linux** (agent-69 on gmktec, the voluntary context switches of every task, 30 s, a debug build of `488ff6992` without this change and
without t-13731's): the node 200 a second with no agent, 226 with 8 quiet ones, 227 when each holds a Mesh connection; the hub 71 to 92; the
keeper 21; the supervisor 0. The threads are the same with the same figures: uplink 48, inbox writer 20, keeper 21, the hub's links 52, stop
watch, workspaces, Git and control 10 each. The other seven at 10 each are those t-13731 put to sleep. The 8 terminals took 22 there.

**After the two changes, on Linux** (agent-69 on gmktec, the same count over 30 s, 8 quiet fake agents, no window; the published 0.3.97
against `06ac0e446`): the node 226.8 → 115.9 a second, the hub 89.4 → 51.1, the keeper 20.5 → 21.4, the supervisors 0. CPU time is not
compared: one is a release build, the other a debug build.

#### A minute in tenths of a second, and the discovery port (t-19500, 2027-01-02)

Two waits looked ten times a second whether they had to stop, and nothing else. Linux (gmktec), release builds, hub and node in a scratch home
without a keeper, 8 fake agents that do nothing, each thread's own voluntary switches over 60 s, one run each (two before):

| Wake-ups a second | No agent, before → after | 8 quiet agents, before → after |
| --- | ---: | ---: |
| node | 43, 43 → 25 | 57, 56 → 38 |
| hub | 37, 39 → 18 | 40, 40 → 18 |

- **Node, `agora-uplink`:** it woke 25 times a second, 18 of them for this: the notice to a hub that was replaced is tried once a minute, and that minute was 600 waits of
  100 ms. It is one wait now. The stop ends the runtime and the task with it, so nothing waits longer for it.
- **Hub, two threads without a name, 10 each:** what answers a machine that looks for a hub (IPv4 and IPv6) waited 100 ms at a time on its
  socket. It waits 5 s now, and closing ends that wait with an empty datagram to the socket's own address, sent again every 50 ms until the
  thread is gone; the datagram only wakes, the stop ends. The listener for a takeover's votes does the same. This is also why of two hubs on one
  computer the one started first woke 31 times a second and the other 11: only the first gets the port.

With no agent the two together are at 43 a second, under the 50 proposed above. Most of what is left: with 8 agents each terminal's own
question once a second (8), supervision (7), the activity lines and the ping (7), the inbox writer (2); in the hub its runtime (9) and the
look at the write-ahead log (4).

#### Looking whether the keeper still runs, on macOS (t-19500, 2027-01-02)

With 8 quiet agents a Mac's node woke some 75 times a second more than with none, and Linux did not. 63 of them were one look: whether the
keeper's process has ended, asked about 56 times a second by `agora-supervise` (in each pass, for each agent). On macOS a `kevent` with a time of
0 does not wait, yet each one counts as a wake-up (2,000 looks, 2,000 wake-ups; `poll` of a kqueue too). `kevent64` with
`KEVENT_FLAG_IMMEDIATE` asks the same and counts none. One Mac, debug builds, hub, node and keeper in a scratch home, the system's own count
(`ri_interrupt_wkups`) over 60 s, two runs each in turn:

| Wake-ups a second | Before | This look mended | With the two waits above too |
| --- | ---: | ---: | ---: |
| node, 8 quiet agents | 109, 116 | 51, 51 | 34, 34 |
| keeper, 8 quiet agents | 10, 10 | 3, 3 | 3, 3 |
| node, no agent | 39 | 39, 38 | 22, 22 |
| hub, no agent | 31 | 31, 31 | 12, 11 |

The processor time of the node did not change with the look (1.2 to 1.4 % of one core with 8 agents, 0.4 % with none, debug build).

#### How much of the idle node goes to the inbox writer? (t-13360)

On WHITE at `8f4eb36c2` two instrumented release runs with 40 quiet terminals attributed 78.8% and 81.1%
of node cycles. Each used the last two minutes of a 150-second sample after settling. The first overlapped
brief status checks on the host. The shares include work called from the named scope.

| Work | First | Second |
| --- | ---: | ---: |
| Git watcher | 25.00% | 24.12% |
| Supervision loop | 23.51% | 21.23% |
| Inbox writer | 15.12% | 12.71% |
| Mesh accept loops | 0.43% | 0.37% |

Every 50 ms the inbox writer asks for messages after each cursor and compares the read marks. Even when
there was nothing to read or write, it built both paths for every run. Each conversion of a 16-byte run ID
formatted 16 strings. Delaying path construction keeps the same polling interval, recovery of unreadable files,
mark-before-inbox order and retries, including a failed write of an empty inbox.

**Comparisons.** A was `8616870a3` on WHITE and gmktec. B deferred the paths and also tried omitting
`git diff --shortstat` when the same round's verified status had a commit and no changed entries.
The comparison kept the existing checks on each Git invocation. Both versions ran one node and a loopback
hub with no window. Fake agents shared one clean repository. Each run settled for 20 seconds, then measured
process CPU for 120 seconds. Values are percentages of one core in run order.

| System | Agents | A | B | B | A | Mean A → B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Windows | 1 | 1.237 | 0.938 | 1.172 | 1.224 | 1.231 → 1.055 |
| Windows | 14 | 1.563 | 1.224 | 1.068 | 1.719 | 1.641 → 1.146 |
| Windows | 40 | 1.953 | 1.472 | 2.032 | 1.862 | 1.908 → 1.752 |
| Linux | 1 | 0.708 | 0.700 | 0.692 | 0.717 | 0.713 → 0.696 |
| Linux | 14 | 1.500 | 1.383 | 1.408 | 1.525 | 1.513 → 1.396 |
| Linux | 40 | 2.850 | 2.608 | 2.600 | 2.891 | 2.871 → 2.604 |

The two Windows pairs at 40 went in opposite directions. To isolate the costs, compare individual threads.
On macOS the pair used `45f215162`, a node alone, 40 quiet shell processes, 20 seconds to settle and one
120-second sample per build in A then B order. An earlier A measured 2.076% on the same Mac.

The table below gives the percentage of one core at 40 agents. Windows used one additional 120-second
pair with thread CPU time and cycle counters. Linux uses the means of the two runs per build above,
from the node's task counters. macOS used thread CPU time from `proc_pidinfo`.

| System | Node A → B | Inbox writer | Git watcher | Supervisor |
| --- | ---: | ---: | ---: | ---: |
| Windows | 2.162 → 1.824 | 0.326 → 0.091 | 0.521 → 0.365 | 0.482 → 0.495 |
| Linux | 2.871 → 2.604 | 0.359 → 0.138 | 0.058 → 0.042 | 0.638 → 0.629 |
| macOS | 2.244 → 1.882 | 0.538 → 0.177 | 0.152 → 0.137 | 0.483 → 0.502 |

The inbox writer used 62–72% less CPU across the three systems. On Windows its cycles per second fell from
14.86 to 5.67 million. The Git watcher fell from 20.77 to 15.64 million cycles per second there.
The Git differences on Linux and macOS are too small to draw a conclusion. The 40-agent Mesh listeners
on Linux still used 1.033 and 1.092 points of a core in A, and on macOS 0.687. **All three nodes remain
over the 1% target.** The systems ran different workloads, so compare builds on each machine separately.

**Response times on WHITE.** In separate runs 39 terminals stayed idle and the 40th was a test process
that recorded a timestamp just before exiting and on starting. `agora events --json` polls every 200 ms.
Stop command time includes launching the CLI. A headless Chromium session with 40 quiet terminals measured
a tracked edit and its reversal to the first animation frame after the changed-file indicator appeared or
disappeared. Each row has 20 observations per build. Times in milliseconds are p50 / p95 / maximum.

| Action | A | B |
| --- | ---: | ---: |
| Successful exit to CLI event | 233 / 359 / 362 | 225 / 336 / 359 |
| Failed exit to next process, including the one-second delay | 1235 / 1278 / 1319 | 1214 / 1247 / 1274 |
| Failed exit to restart event | 1269 / 1400 / 1421 | 1258 / 1389 / 1397 |
| Stop to CLI event | 187 / 239 / 490 | 160 / 216 / 228 |
| Stop command returns | 206 / 269 / 622 | 203 / 289 / 367 |
| Edit appears | 2870 / 4905 / 5437 | 2878 / 4950 / 5424 |
| Restore appears | 2879 / 4954 / 5474 | 2872 / 4913 / 4953 |

The stop command and edit p95 rose by 21 and 46 ms respectively. The watcher still waits five seconds
between rounds. These small samples cannot establish a change of that size reliably.

**Why the supervisor still checks every 100 ms.** Each pass checks exits, scheduled restarts, adapters
and terminal state. It takes a snapshot of agents, processes, usage and session targets under the lock,
then records changes, launches planned restarts outside the lock, each on its own thread, and handles pending messages, approvals,
jobs and writes. Notices and resource readings have separate deadlines. A future design could wake on
process exit, adapter output or a new request and wait at most until the next deadline. That requires
signals from the holder as well as local processes, and must preserve shutdown, retry and restart timing.
The supervision cadence did not change.

#### What wakes supervision on Linux (t-13360)

The node's `agora-supervise` thread finishes a pass and then waits 100 ms.
The Git watcher, per-agent mesh listeners, inbox writer and terminal actors
have separate waits. A longer supervision interval would also delay these
checks unless each has a wake or a deadline.

| Work on the supervision thread | Event or time needed before slowing the loop |
| --- | --- |
| Stop and changes under the supervisor lock | A stop, start, resume, adoption, handoff, visibility or policy change. Keep the test hold independent. |
| Local and held PTY exit | Both actors publish status in `program_ended` after draining. Register under the lock that reads exit status and wake after publishing and unlocking. |
| Pending launch and terminal detection | Earliest restart, resize nudge, foreground lookup (shell every 2 s), detection and confirmation, with input and visibility changes able to advance the deadline. |
| Adapters, held jobs and terminal modes | Reader readiness, disconnection, kept-end queue, restart deadline, mode check on every tick (ADR-0201) and bounded writes still due. |
| Process and session records | Grant, holder, account, fork, run and PID changes, session file scan (3 s), usage read (1 s), scan (5 s), final usage on exit and write retries. |
| Quota and login routes | File, status and command results, work state changes and timed rechecks. |
| Dispatch, notices and shared items | Queue arrival, typing and readiness, expiry, unread changes, notice check (1 s), team sweep (2 s), overdue check (60 s) and shared-item retries. |
| Chat, approvals and sign-in | Request arrival, cancellation, loss of a live person, chat flush and each expiry. Keep wall-clock checks and refusal delivery outside the lock. |
| Resources, jobs, ledger and buffered events | Running count, budget, link and job changes, agent samples (10 s), machine and memory checks (30 s), ledger retry (1 s) and pending publications. |

A possible exit wake is a channel with one place for the whole node.
A full place already promises another scan. A receiver must fall back
to a timed wait on disconnection. Calling `recv_timeout` repeatedly on a
disconnected channel would spin. Adding the wake alone would leave the
same steady idle work, so it remains a design note.

**Linux measurements on blackview, 2026-12-23.**

One offline release node (8dde7e609), 40 held test terminals, 30 seconds to settle,
then three consecutive minutes. The connected fixture completes MCP initialization
once per terminal, without an open call. No hub. Node CPU is from `/proc/PID/stat`.
Thread CPU and times scheduled per second are from `schedstat` for threads present
at both ends of each minute. CPU is percent of one core. Other work ran on this
machine, so compare scheduling rates rather than CPU between runs.

| Connections | Minute | Node | Supervisor | Listeners | Listener runs/s | Connection CPU | Connection runs/s |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 0 | 1 | 2.733 | 0.661 | 1.332 | 399.9 | 0.000 | 0.0 |
| 0 | 2 | 2.733 | 0.672 | 1.341 | 400.3 | 0.000 | 0.0 |
| 0 | 3 | 2.733 | 0.688 | 1.347 | 399.9 | 0.000 | 0.0 |
| 40 | 1 | 2.566 | 0.508 | 0.858 | 400.7 | 0.620 | 387.0 |
| 40 | 2 | 2.783 | 0.549 | 0.941 | 401.1 | 0.644 | 386.8 |
| 40 | 3 | 2.766 | 0.552 | 0.945 | 400.7 | 0.640 | 387.1 |

Supervision took 0.51–0.69% of one core. Keep its 100 ms interval until the
events and deadlines above can wake it. The two sets of Mesh threads together
used 1.48–1.59% with one open connection per terminal.

#### Idle Mesh reads on Unix (2026-12-23)

On blackview, two release builds of `bb9f8f66d`, first unchanged, then with both the listener
and connection changes. Each offline node held 40 test terminals with one initialized MCP
connection each, no open calls. After 30 seconds to settle, three consecutive minutes
of CPU time as percent of one core. Scheduling counts come from per-thread `schedstat`.
The client sent one ping per connection after all three minutes.

| Build | Minute | Node | Listeners | Runs/s | Connections | Runs/s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Before | 1 | 2.749 | 0.889 | 400.9 | 0.630 | 387.1 |
| Before | 2 | 2.699 | 0.886 | 401.0 | 0.618 | 387.7 |
| Before | 3 | 2.733 | 0.884 | 400.9 | 0.636 | 387.0 |
| Both | 1 | 1.400 | 0.018 | 8.0 | 0.016 | 7.7 |
| Both | 2 | 1.333 | 0.018 | 8.0 | 0.017 | 7.9 |
| Both | 3 | 1.383 | 0.018 | 8.0 | 0.018 | 8.0 |

First reply in ms (p50 / p95 / maximum, nearest rank, 40 per build).
Before 0.059 / 0.081 / 0.121 and Both 0.059 / 0.088 / 0.129.

Together the changes lowered mean node CPU from 2.73% to 1.37% of a core.
The median first reply time was unchanged to the nearest microsecond. The
small sample shows a slightly longer tail with both changes.

A connection waits up to five seconds for new input only after initialization
on a known non-host terminal with nothing outstanding. New input wakes it
immediately. Closing the stream ends the wait on shutdown. Unknown runs,
host notifications, requests still waiting, shared launches that can be revoked
and incomplete lines keep the short timeout.

Of the remaining 1.37%, supervision used 0.63%, terminal actors 0.18% and the 50 ms inbox writer 0.14%.
Git used 0.055%, browser notices 0.036%, Mesh reads and listeners together 0.035%. Each smaller 100 ms loop used at most 0.021%.
Threads present at both sample boundaries accounted for 1.24% of a core. The rest was unattributed.

#### An untouched browser window on Linux (2026-12-23)

On blackview at `bb9f8f66d`, a Chromium window at 1440 × 900 showed one project
with 40 fake agents (10 working, 30 idle) and no new terminal output. Agents
included the default pane. Each sample lasted 75 seconds after settling. The
production build used React profiling. The main thread column uses CDP
`ThreadTime`, the compositor column uses Linux `schedstat`. Both are percentages
of one core. Headless Chromium still reported a visible page after minimizing.
The hidden samples set the document visibility properties and dispatched
`visibilitychange`, so they measure the app without browser background throttling.

| Place | Visibility | Live events | React commits | Main thread | Compositor |
| --- | --- | ---: | ---: | ---: | ---: |
| Home | Visible | 41 | 11 | 0.933% | 3.048% |
| Home | Simulated hidden | 81 | 10 | 0.448% | 0.074% |
| Agents | Visible | 81 | 16 | 1.880% | 3.266% |
| Agents | Simulated hidden | 81 | 18 | 0.893% | 0.084% |

The two Home sections together averaged 2.43 ms per visible commit in which
they rendered and 2.47 ms when hidden. The whole tree averaged 4.28 and
5.05 ms respectively. Resource and reachability events continued to arrive.

In separate ten-minute simulated hidden samples, JavaScript heap after forced
collection went from 17.307 to 17.342 MiB for Agents (409 events) and from
16.374 to 16.691 MiB for Home (410 events). These two readings per page
cannot establish a long-term growth rate. Other jobs overlapped these samples.

#### Agent list updates on Linux

On blackview, a Chromium window showed 40 fake agents (10 working, 30 idle)
with the state ring. The hidden state was simulated as above. The same
production profiling build could draw the default row contents directly or
skip drawing it again when its displayed values were unchanged. In three
pairs (direct first, then second, then first), each run measured 30 idle
seconds followed by 30 seconds replaying the same 40 reachability and
40 resource events. Ten batches of eight arrived three seconds apart.
Each replay produced 18 React commits.

| Main thread time | Direct | With unchanged rows skipped |
| --- | ---: | ---: |
| Idle, ms/s | 5.75 | 5.49 |
| During replay, ms/s | 19.90 | 17.19 |
| Per event after subtracting idle time, ms | 5.31 | 4.39 |

The per-event cost fell in all three pairs (5.52 to 5.07, 5.08 to 4.19,
5.32 to 3.90 ms). The idle difference of 0.026 percentage points of one
core was within noise. These results cover one machine and this workload.

#### Returning unused memory on Linux (t-13492, 2026-12-23)

After the running agent count falls and stays unchanged for 30 seconds, the node asks
glibc to return unused pages, at most once in five minutes. Another fall restarts the
wait. A rise cancels it. A separate worker runs `malloc_trim(0)`.

After ten mixed rounds and a 15-second pause, anonymous node PSS was 28.5 MiB
with two calls and 48.3 MiB without them. The calls took 2.004 and 2.048 ms.
In a separate test, a terminal exchanged numbered lines continuously while
the count fell from 41 to 40 twenty times. In alternating control and trim rounds,
the median of the longest delivery gaps in a 250 ms window around the request
was 1.09 and 1.46 ms respectively. The maxima were 2.60 and 3.54 ms.
No clear visible interruption, some wider tails, no claim of equality.
See the [service measurements](../reviews/2026-12-22-service-long-run.md).

The hub asks in the same way (t-19270), once after a burst of large moments: a stored board of a megabyte or more, or a window that was
sent a snapshot. The burst is over ten seconds after the last of them, or after a minute, and there is at most one call a minute. A hub
where neither happens never asks.

On Linux (2027-01-01, gmktec, release, a made board of 19,000 cards, calls from 24 threads in turn, two rounds): two minutes after the burst
the hub holds 273 and 275 MB instead of 564 and 565, with two calls a round, the longest 31 ms. The few board calls and keys that fell into
one were not slower than the others. A claim right after such a call is not slower than one without: medians 170 beside 172 ms and 204
beside 213, 40 and 40 claims in turn, two runs. All but the first of those calls had only about 18 MB to give back, so a claim after a large
one was seen once a run.

### History replay (ADR-0100 step 2, 2026-11-22)

`cargo run --release -p agora-bench -- history` (Linux, development machine, 30 runs). The lock figures are the capture that runs under
the terminal's lock for a 200×50 terminal whose 2000-line scrollback is full of 200-column lines; the switch figures are a real node on
this machine, from the `TerminalSubscribe` sent on its control socket until the size frame after the repaint arrived.

| Figure | Result | Note |
| --- | --- | --- |
| Lock held for a full 2000-line, 200-column history | p50 5.4 ms, max 5.9 ms (plain); p50 4.0 ms (a colour every 4 characters) | the coloured case stops near the byte cap, at 631 lines; formatting after the lock: 0.1 ms and 2.9 ms |
| Bytes per attach | 404 100 (plain, 2000 lines, 25 frames); 521 768 (coloured, 32 frames, the cap); repaint 11 176 | through the node: 426 100 bytes of history in 27 frames (2000 lines, a colour per line) |
| Terminal snapshot after switching, ≤ 150 ms | full history p50 6.2 ms, p95 6.7 ms; without history p50 0.3 ms | on one connection |
| The same on a new connection per subscription | before #958: full history p95 111 ms, without history p95 94 ms. After (#967, 50 runs): Linux full history p95 9–12 ms, without history p95 0.5 ms; Windows full history p95 107.71 → 12.48 ms, without history 94.78 → 1.14 ms | the node's uplink opens one for each subscription the hub routes. The difference was the control socket's accept loop, which slept 100 ms between tries; it now waits for the connection (`LocalListener::accept_timeout`), so a new connection costs about what an open one does |
| Ended agents' screens kept in memory (ADR-0100 Amendment C), ≤ 8 MiB | 16 agents that each printed 3000 coloured lines at 120×40: 1.9 MB held, the largest 121 KB; a tick's look at the list 0.8 µs | `sixteen_busy_agents` in `crates/agora-node/src/terminal/ended.rs` (Linux, unoptimized build, 2026-12-24); the copy is the capture above, after the process ended and off the supervisor's lock |

The budget holds, so the cap stays at 512 KiB. The lock hold delays that terminal's own output by up to about 6 ms once per attach that
asks for history; input is not behind it (it goes to the PTY on the caller's thread).

The window writes the history and the repaint in one synchronized write (ADR-0100 step 3, `renderer.ts`, `reset`), once per attach that
asked for it, never on the output path. Measured in Chromium (xterm.js 6.0.0, DOM renderer, 15 runs, from the write until the frame
after it was parsed) for a 200×50 terminal with a full 2000-line, 200-column history: p50 23 ms, p95 75 ms (415 KB, plain); p50 29 ms,
p95 42 ms (923 KB, a colour every 4 characters, above the node's 512 KiB cap). With the node's p95 of 6.7 ms that keeps "terminal
snapshot after switching" under 150 ms, and it is one paint: the screen is not drawn until the repaint has been parsed.

### Screen detection (ADR-0117 step 1, 2026-11-28, on `0816d5bd`)

`agora-bench detection [--ticks N]` (`bench/src/detection.rs`) replays every captured screen of the shipped terminal manifests onto 50
terminals (the 24 screens repeated) and times one detection tick, `Detector::detect` on each terminal, as the supervisor's check does.
Today the node reads the grid for detection under each terminal's lock, so one terminal's detection is how long that lock is held.
Release build, Linux development machine, 300 ticks:

| Figure | p50 | max |
| --- | --- | --- |
| One tick, 50 terminals | 886 µs | 1.08 ms |
| One terminal (its lock held) | 19.6 µs | 74.6 µs |

This is the baseline every later ADR-0117 step (the timing gate, hold rules, anchored regions and their per-tick row snapshot)
reports against.

ADR-0117 step 4 (anchored regions and the per-check row snapshot), same machine and build, 300 ticks: tick p50 854 µs (max 1.40 ms),
one terminal p50 18.8 µs (max 97.7 µs); the new third figure, one terminal's detection by a four-rule anchored manifest
(`bench/src/detection.rs` `ANCHORED`) on the same screens, p50 19.2 µs (max 68.6 µs). At the largest bounds a manifest may set (both
anchors `search = 200`, `above(box_top, 200)`) it is p50 19.5 µs (max 63.8 µs): the snapshot never holds more rows than the screen
has, so one check reads each row of the live screen at most once, as `bottom_non_empty_lines` already does; `above` reads further
rows only while blank rows keep it short of its `n`.

ADR-0117 step 4, the rest (2026-11-30): the node now holds a terminal's lock only to read the screen (`Detector::read`: every region's
text in one pass) and matches the rules after letting it go (`Detector::decide`); the benchmark's new figure is that read. Reading is
most of detection (p50 19.6 of 22.1 µs before), so the split alone took the lock from 22.1 to 19.6 µs; a row read into a string sized
for the row once (`alacritty.rs` `line`) took it to 13.0 µs. Same machine, release, 400 ticks, three runs (2026-11-30, the max is
noisy on a shared machine):

| Figure | Before (p50 / max) | After (p50 / max) |
| --- | --- | --- |
| One tick, 50 terminals | 1.01 ms / 1.44 ms | 722 µs / 1.39 ms |
| One terminal's detection | 22.1 µs / 74 µs | 15.6 µs / 56–70 µs |
| Of it, the lock held (the screen read) | 22.1 µs (all of it) | 13.0 µs / 70 µs |

Screen-check pacing (AERO, 2026-12-26, t-14087/t-15565): every terminal uses the same adaptive interval, starting at 100 ms,
doubling every four unchanged readings up to 2 s; a pending state change uses 100 ms. No shipped caller ever set a terminal hidden.
In one 12 s run each, 16 fake agents redrawing every 50 ms used 62 ms/s of node CPU with two screen rules and 65 without them;
when their text changed between working and idle every 2 s, 56 and 51 ms/s. Published 0.3.102 code, release build, quiet AERO,
scratch home; process CPU time. These single runs do not isolate rule cost. The hidden rate was not wired and was not measured,
nor were 1/8 agents or large screens. The unused visibility switch was removed without changing the shipped pace.

### Hub cold start against history size (architecture review R4, 2026-11-14)

The hub rebuilds its view by replaying its whole event log at start (`View::rebuild`), so its cold start grows with history. Measured
with `crates/agora-hub/tests/startup_measure.rs` (ignored; `AGORA_MEASURE_DB=<copy of a hub.db>`, release build, Linux), on a copy
of a real hub's log of 20 982 events from 26 hours (5 machines, 17 agents), repeated to make longer histories with the same view:

| Events | Database | Rebuild | `Hub::open` |
| --- | --- | --- | --- |
| 20 982 | 2.4 MiB | 18 ms | 43 ms |
| 209 820 | 22 MiB | 125 ms | 119 ms |
| 1 049 100 | 110 MiB | 591 ms | 649 ms |
| 2 098 200 | 220 MiB | 1 160 ms | 1 127 ms |

About 0.55 ms per 1 000 events: the 500 ms budget is passed near 900 000 events. **96% of that log was `AgentUsageReported`**
(20 104 events; one agent alone wrote 11 751, about 7 a minute). The node now gathers usage reports of one agent, model and currency
for 5 s and logs one (`agora-node::usage_merge`; sums are exact, so totals do not change). On the same log that leaves 5.5% of the
usage events, which moves the budget from about three months of such use to years. A projection checkpoint (replaying only the log's
tail) stays the next step if a hub's history still grows past it; it needs its own design for versioning, corruption fallback and
backups.

#### Re-measured on today's log (2026-12-13, t-6782, ADR-0135 decision 1)

The same test, on a read-only snapshot (SQLite's backup API) of gmktec's standby copy of blackview's hub log: **514 258 events**
over 31 days (2026-11-11 to 2026-12-12), 118.5 MB of payload, 7 nodes and 497 agents in the view. The test now counts an event whose
body it cannot read as `(no body)` and takes `AGORA_MEASURE_COPIES` (it still repeats 1, 10, 50 and 100 times by default; a log this
size repeated 100 times is tens of GB). Release build of `agora-hub`, Linux, AMD Ryzen 7 PRO 6850H (gmktec-ubuntu), no other cargo
running, three runs; the snapshot was deleted afterwards.

| Events | Database | Rebuild (3 runs) | `Hub::open` (3 runs) |
| --- | --- | --- | --- |
| 514 258 (the log as it is) | 149 MiB | 610, 546, 549 ms | 612, 599, 593 ms |
| 1 028 516 (twice over) | 298 MiB | 1 101, 1 087, 1 080 ms | 1 130, 1 087, 1 101 ms |

**The log is over the 500 ms budget now: `Hub::open` takes about 0.6 s, 20% over.** The cost is about 1.15 ms per 1 000 events,
twice the 0.55 of 2026-11-14, so the budget is passed near 430 000 events. Twice the events takes twice the time, so the replay
is still linear. Why the rate doubled was not measured (the view holds more agents and kinds, and the events are bigger).

What the log is made of (events, then share of the events):

| Kind | Events | Share | Payload |
| --- | --- | --- | --- |
| `AgentUsageReported` | 178 395 | 34.7% | 10.2 MB |
| `MessagePosted` | 93 127 | 18.1% | 78.9 MB (66.5% of all payload) |
| `AgentUnreadChanged` | 58 822 | 11.4% | 10.8 MB |
| `NodeResources` | 54 569 | 10.6% | 5.4 MB |
| `AgentStateChanged` | 40 697 | 7.9% | 1.5 MB |
| `LeaseGranted` / `LeaseReleased` | 24 589 / 16 484 | 4.8% / 3.2% | 3.3 MB |
| `WorkspaceStatusChanged` | 16 624 | 3.2% | 1.9 MB |
| every other kind | 30 951 | 6.0% | 6.6 MB |

Usage reports are still the biggest kind but are 35% of the log, not 96%, since the node merges them (`usage_merge`). The rest is
chatty by count (unread counts, node resources, state changes and leases are 38% together) and Team chat is two thirds of the bytes.
The 500 ms budget is therefore passed by a hub with about a month of five-agent-plus use, not by one kind alone.

Per ADR-0135, decision 2 (replay checkpoints) is now due. A cheaper first step may exist: in the view,
`NodeResources`, `AgentUnreadChanged` and `AgentStateChanged` overwrite the node's or agent's earlier figures (latest wins), so
coalescing them at the source (as usage reports are) would shrink the log before a checkpoint format is built. That is a design
question, not measured here. The choice is the
maintainer's; it is card t-6820 ("Decide: ADR-0135 decision 2").

**Update 2026-12-15 (t-6820):** on a copy of blackview's real log (565 370 events), `Hub::open` takes 668, 690 and 740 ms on a quiet machine: over the budget. Skipping repeats takes out 0.5% of the log, merging the chatty kinds at the node cannot reach it, and a replay on three threads was 25–40% slower than one thread. The next step is the checkpoint, planned in [the dated review](../reviews/2026-12-15-hub-replay-checkpoint-plan.md).

**Update 2026-12-15 (t-6820, built):** the hub now makes a replay checkpoint (a byte copy of its projection and task history, in two private files `hub.db.replay.0` and `.1` beside the database, never in it) from a thread of its own: after 50 000 new events, hourly if anything is new, and at a clean stop. A start reads the newest one that is whole, from this build and still true of the log, and replays only the events after it; anything else replays the whole log. On the same real log copy (quiet window, three runs, view, task history and position equal to the whole-log start at every cut): whole log 700 / 708 / 741 ms; checkpoint 1 000 events back 8 / 7 / 7 ms; 50 000 back 75 / 79 / 80 ms; half the log back 434 / 429 / 405 ms. The first checkpoint of a hub that has none costs a background replay of about 660 ms; a stop's last one costs 12 to 75 ms (and none when the newest is over 100 000 events behind), with a 1 s wait (about 2 s at most if a write is still running).

#### Where a whole replay spends its time (t-14091, 2026-12-24)

`crates/agora-hub/tests/replay_split.rs` (ignored; release build) makes a log of 500 000 events with the shares of the real one of
2026-12-13, 7 nodes and 490 agents, and prints the thread's processor time for each part. Blackview (Ryzen 5 7430U, Linux), one other
cargo run beside it, median of five passes (lowest to highest):

| Part | Processor time |
| --- | --- |
| Read, every row copied out of SQLite (before) | 211 ms (205–214) |
| Read, a page of payloads in one buffer (now) | 104 ms (101–106) |
| Read into one buffer, and decode | 211 ms (204–219) |
| Whole replay before: copied read, decode, fold | 552 ms (532–585) |
| Whole replay now, `View::rebuild` | 445 ms (433–458) |

A replay needs an event's position and payload only, so `EventStore::replay_page` reads a page of them into one buffer that is used
again, instead of making a list of rows with the producer's name in each: 19% less. The store is held for the read alone, for less
time than before, so the hourly checkpoint of a hub at work keeps its writes waiting less. The rest is about a quarter for decoding
and half for the fold: from 0.1 to 1.1 µs for each common kind (a message most, then a lease), no single part of it stands out. An
earlier run beside more programs took 2.6 times as long for the same work and gave the same share, so compare the rows of one run,
not runs with each other. Clock time was too uneven for a figure of a start.

### What a returning window costs the hub (t-13514, 2026-12-22)

A window that comes back with a cursor gets the events it missed, up to 10 000 of them or 8 MiB. Up to 0.3.93 the hub decoded them all
at once (about 13 MB for 9 900 small ones) and kept them until that window's connection ended; what it freed then stayed with the
allocator, once per thread that had served such a window. Now it reads them 250 at a time as they are sent, and drops each once sent.

Linux, release builds, an own hub per column, a synthetic log of 1 100 000 events (273 bytes each on average), windows 9 900 events
behind; anonymous memory / peak resident set since the row before, in MB. "Dropped once sent" is the smaller fix that was tried first.
One run each on a quiet machine (load under 4); a run beside other work gave the same picture.

| | 0.3.93 | dropped once sent | read in pages (now) |
|---|---|---|---|
| whole log replayed, no window | 20 / 35 | 20 / 36 | 20 / 36 |
| 5 fresh windows | 19 / 35 | 20 / 38 | 19 / 38 |
| 10 returned windows, one after another | 151 / 167 | 54 / 78 | 22 / 41 |
| all closed | 129 / 166 | 48 / 72 | 22 / 41 |
| 10 returned at the same moment | 260 / 277 | 112 / 147 | 24 / 43 |
| 5 returned on a slow line (100 KiB/s) | 247 / 263 | 103 / 137 | 25 / 43 |

With one malloc arena (`MALLOC_ARENA_MAX=1`) 0.3.93 still held 138 MB with ten returned windows open: that part was held, not only
kept by the allocator. The replay of the log at a start is not a holder: 20 MB with no window. Opening the port took 0.95 to 0.98 s with
the whole log to replay (the first start after an update, by design) and 55 to 64 ms from a replay checkpoint. The memory of the hub
in daily use (544 MB in nine arenas, which led here) has the same shape, but was not traced to this cause.

### Hub delivery during local-board churn (t-803, 2026-12-04)

Blackview, Ryzen 5 7430U, release build of `489fcefeb`. The hub used two distinct pinned CPU cores and SQLite on disk.
The synthetic producers and the 50 authorized window readers ran in separate processes on other cores, over loopback TLS.
All windows subscribed to the same event stream. Each trial offered 78,000 board events at 5,200/s, either 260 every 50 ms
or 52 every 10 ms. Applied rate includes the time to the last producer acknowledgement. RSS is the hub process peak from
Linux `/proc`, in MiB. The host retained its normal memory limit.

| Nodes | Retained cards | Windows | Batch interval | Applied events/s | Hub peak RSS | Drops / 50 |
| ---: | ---: | --- | ---: | ---: | ---: | ---: |
| 1 | 2,000 | Legacy | 50 ms | 5,165 | 108.6 MiB | 50 |
| 1 | 2,000 | Modern | 50 ms | 5,166 | 91.8 MiB | 50 |
| 1 | 4,095 | Legacy | 10 ms | 5,168 | 166.6 MiB | 49 |
| 1 | 4,095 | Modern | 10 ms | 4,979 | 111.3 MiB | 44 |
| 1 | 2,000 | Modern, raw readers | 50 ms | 5,165 | 90.2 MiB | 50 |
| 100 | 4,095 across 100 boards | Modern, raw readers | 10 ms | 4,548 | 114.9 MiB | 47 |

Hub RSS stayed below 300 MB in these runs. Sustained delivery to 50 windows at 5,000 events/s missed the budget.
The 100-node run rotated the writer per batch, missed the applied rate as well, and retained three original subscriptions.
Every run recovered the dropped windows after ingest stopped, and all windows reached the final position and agreed on the board
titles. Decoding readers resumed by cursor. Raw readers skipped event bodies during load and verified the final state with a
fresh snapshot.

The raw-reader run split the 50 windows among ten processes pinned to three physical cores. The busiest reader core used
about 50% in the first 500 ms, and the processes used 11.5–14.0% of one core each. They received 113,244 event frames, about
70,200/s until the last close. Sampled TCP send and receive queues peaked at about 15 KiB per window. The first positive poll
of the hub's subscriber-drop counter was 0.70 s into the run. The window sockets closed at 1.20–1.61 s as queued work drained.
The decoded repeat with five windows per process also lost all 50. These runs place the measured limit on the hub's delivery path.

The hub's per-subscriber channel holds 1,024 events and drops the subscriber when its queue fills. It has a count limit.
Consecutive groups of 1,024 offered events encoded to 89,290–95,579 bytes in this fixture, including their input frame envelopes.
That range describes the input wire size. Since t-2887 (below) the channel holds a shared reference to the one event the hub
keeps, not a copy per subscriber.

### Legacy board refresh and per-subscriber copies (t-2887, 2026-12-06)

The [t-803 fixture](#hub-delivery-during-local-board-churn-t-803-2026-12-04) (`legacy_local_board_refresh`, ignored, in
`crates/agora-hub/src/server/client/legacy_refresh_measure.rs`) ran in process on gmktec (AMD Ryzen 7 PRO 6850H, 16 threads),
release build, with 50 windows and 10 ms batches. Hub CPU is the `board-hub` thread's CPU time from `/proc` between `PERF_START` and
`PERF_END`; that thread also serves the windows. Peak RSS is the fixture process's peak. Before is `29d350604`, after is the same tree
with the change. The 2,000-card rows are two alternating runs each.

| Cards, offered rate | Windows | Applied events/s before → after | Hub CPU before → after | Peak RSS before → after |
| --- | --- | ---: | ---: | ---: |
| 2,000, 5,000/s | Legacy | 4,902 / 4,882 → 4,988 / 4,990 | 10.61 / 10.89 s → 5.62 / 5.63 s | — |
| 2,000, 5,000/s | Modern | 4,995 / 4,999 → 4,999 / 4,999 | 6.08 / 6.16 s → 3.92 / 3.94 s | — |
| 4,095, 5,200/s | Legacy | 4,750 → 5,072 | 12.58 s → 6.64 s | 360.4 → 151.4 MiB |
| 4,095, 5,200/s | Modern | 5,199 → 5,197 | 6.35 s → 4.01 s | 150.3 → 125.3 MiB |

No run dropped a window, and every window reached the modern reference's final board. A legacy window still gets about one
replacement snapshot a second while cards are removed (14.7 per window in a 15 s run). Its worst p95 catch-up delay was
1.06 s before and 1.02 s after. Its bytes did not change (7.4 MB per window).

Three costs were removed. Counters in a scratch build showed where the CPU went:

- **The fan-out copied each event per subscriber, under the hub's lock.** The hub now offers one shared event (`Delivered.event` is
  an `Arc`), and a window encodes it by reference (`positioned_payload`) instead of copying it into the message.
- **Every legacy window copied keys for every board event** to track the cards it was shown (1.8 s of hub time per run). It now
  looks them up by reference, and a refresh keeps them in place.
- **Every legacy window built its own refresh** after a removal, about 1.3 ms each for 2,000 cards and 50 times per removal. The hub
  now keeps the refresh one unscoped legacy window built (`LegacyRefresh`). Every other window like it that has not read past that
  position sends the same refresh. A refresh for an adopted card is still built from the hub's view, which holds the adopting
  event. The hub keeps one such refresh until a newer one replaces it: one snapshot frame (at most the 1 MiB payload cap), the
  events after it, and its card keys.

### Separate processes after t-2887, a busy blackview (2026-12-06)

The [t-803 separate-process harness](#hub-delivery-during-local-board-churn-t-803-2026-12-04) (`load.mjs`, kept outside the
repository with the earlier runs) ran again on blackview with release builds of `29d350604` (before t-2887) and `adea8d1fb` (after),
each row before and after back to back, with the same pinning (hub on CPUs 2 and 4, readers elsewhere). The host was far busier
than on 2026-12-04: nine resident agent sessions and other builds put the load average at 16–21 during the runs. Absolute rates
are therefore not comparable with the table above (row 1 applied 1,328 events/s before, where 2026-12-04 gave 5,165); read only
the pairs.

| Row (nodes, cards, windows, batch) | Applied events/s before → after | Hub peak RSS before → after | Drops / 50 before → after |
| --- | ---: | ---: | ---: |
| 1, 2,000, legacy, 50 ms | 1,328 → 3,128 | 117.9 → 78.0 MiB | 30 → 42 |
| 1, 2,000, modern, 50 ms | 3,718 → 4,701 | 89.1 → 55.9 MiB | 49 → 50 |
| 1, 4,095, legacy, 10 ms | 1,133 → 1,274 | 186.8 → 135.2 MiB | 34 → 43 |
| 1, 4,095, modern, 10 ms | 1,443 → 3,114 | 109.6 → 76.7 MiB | 50 → 50 |
| 1, 2,000, modern raw readers, 50 ms | 4,566 → 2,882 | 89.2 → 56.7 MiB | 50 → 48 |
| 100, 4,095 across 100 boards, modern raw readers, 10 ms | 1,870 → 3,880 | 115.6 → 80.9 MiB | 40 → 47 |

Hub peak RSS fell in every pair, by 30 to 37%. The applied rate rose in five pairs and fell in one. Under this load, both builds
dropped most windows, and every window recovered and agreed on the final board digest. The drops, which are the delivery budget
this harness tests, are not settled by these runs: they need a quiet host (see `docs/backlog/follow-ups.md`). The per-run JSON is
in `.temp_files/t2887-ab/`.

### Separate processes on a quiet gmktec (t-803, 2026-12-08)

The first harness (`load.mjs`) was never checked in. It is rebuilt from the
[t-803 description](#hub-delivery-during-local-board-churn-t-803-2026-12-04) as `scripts/perf-hub-fanout.mjs`, so these numbers
compare with the earlier tables only as well as that description allows:

```
node scripts/perf-hub-fanout.mjs --bin target/release/agora [--rows 1,...,6|all] [--json out.json]
```

**How the rebuilt harness runs:**
- **The hub:** a release hub with SQLite on disk, pinned to CPUs 2 and 4 (two physical cores).
- **The nodes:** each node is a real node link over mutual TLS, with its own enrolled certificate. All of them run in one producer process
  on CPU 6.
- **The windows:** 50 signed-in windows run in ten processes on CPUs 8, 10 and 12. The orchestrator runs on CPU 14.
- **The board:** the nodes seed a board, then offer 78,000 board events at 5,200/s. The batches match the
  [in-process fixture](#legacy-board-refresh-and-per-subscriber-copies-t-2887-2026-12-06).
- **Window modes:**
  - A modern window subscribes with `local_review_boards` only.
  - A raw window reads only each event's position.
- **What is measured:**
  - **Applied rate:** runs to the last acknowledgement.
  - **Drops:** a window counts as dropped when the hub closes it. The hub's `agora_hub_subscribers_dropped_total` agreed in every run.
  - **Catch-up delay:** the time from a batch being sent to a window showing that batch's marker card. It is counted only while the
    window was connected.
  - **Recovery:** a dropped window resumes by its cursor after the load. A raw window checks a fresh snapshot instead.
  - **Agreement:** every window has to end on the final board of a fresh modern window.

**Measured on gmktec** (AMD Ryzen 7 PRO 6850H, ext4 on NVMe, release build of `e58e54377`). Resident agents were idle, there was no
cargo and no browser. The load average was 2.2–4.3 before and 2.2–4.4 during the runs. The CPUs outside the harness were 4–9% busy
during the load.

| Row (nodes, cards, windows, batch) | Applied events/s | Hub peak RSS | Hub CPU | Drops / 50 | First drop | Catch-up delay p50 / p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1, 2,000, legacy, 50 ms | 5,188 | 68.4 MiB | 5.34 s | 50 | 0.39 s | 338 / 602 ms |
| 1, 2,000, modern, 50 ms | 5,188 | 58.5 MiB | 5.67 s | 50 | 0.79 s | 490 / 820 ms |
| 1, 4,095, legacy, 10 ms | 5,177 | 96.5 MiB | 5.84 s | 50 | 0.64 s | 478 / 716 ms |
| 1, 4,095, modern, 10 ms | 5,177 | 77.9 MiB | 5.84 s | 50 | 0.61 s | 385 / 752 ms |
| 1, 2,000, modern raw readers, 50 ms | 5,187 | 57.9 MiB | 5.39 s | 50 | 0.41 s | — |
| 100, 4,095 across 100 boards, modern raw readers, 10 ms | 5,183 | 83.0 MiB | 8.23 s | 50 | 0.78 s | — |

**Against the budget** (100 nodes, 50 clients, 5,000 events/s sustained, ≤ 300 MB RSS):
- **Met:** ingest and memory. Every row applied more than 5,000 events/s, and the hub's peak RSS stayed under 100 MiB.
- **Missed:** delivery to 50 windows, on a quiet host too. Every window of every row was dropped, 0.4–1.4 s into the load. All of them
  recovered after the load, and all 50 agreed on the final board.
- **Fewer windows** (row 2 with fewer windows):
  - 10 windows: no window dropped, but the rate fell to 4,899/s, with a catch-up delay of 659 ms p50 and 925 ms p95.
  - 1 window: 54 ms p50 and 85 ms p95.

**The cause: the windows wait for the hub's lock, which ingest holds most of the time.** The hub's CPU is not the limit. A trace
sampled every 2 ms from `/proc` (`AGORA_FANOUT_TRACE=1`, row 2: each thread's state and, while it waits, its kernel `wchan`) shows
where the time goes:
- **Ingest holds the hub's lock (`Hub::ingest`) for 10.9 s of the 15 s load.** That is 0.14 ms for each event, which caps ingest
  near 7,000 events/s on this machine. Most of that time goes to the store:
  - one WAL commit per event, which wrote 1.36 GB for 78,000 events (about 17 KB per event);
  - the blocking threads that run ingest were 11–12% of samples in `jbd2_log_wait_commit`, waiting for ext4's journal.
- **Every window takes the same lock for every board event.** The live loop in `server/client.rs` calls
  `Hub::local_board_adopted_after` for each `LocalTaskBoardChanged`. That call locks the hub, and it blocks the worker thread, because
  it is a `std` mutex in async code. With 50 windows it is taken 260,000 times a second.
  - The hub's two runtime workers were 46–47% of samples in `futex_do_wait` and only 6% running. They were idle (`ep_poll`) 44–46%
    of the time, so the hub used 6.1 CPU-seconds of the 30 its two cores had.
  - Each window's live queue holds 1,024 events, about 0.2 s at 5,200/s. It fills, and the hub drops the window.

The windows were not the limit either: each reader process used at most 2% of a core. Their sockets' receive queues and the hub's send
queues peaked at 8–25 KiB; one row reached 273 KiB.

### Windows read the board's adoption without the hub's lock (t-4538, 2026-12-09)

The fix for the [t-803 cause](#separate-processes-on-a-quiet-gmktec-t-803-2026-12-08) comes in two steps:
1. **No lock for the check.** Ingest publishes `View::local_board_adopted_at` in an atomic right after the projection applies an
   event, before any window gets the event. `Hub::local_board_adopted_after` returns `false` from that atomic when nothing was adopted
   after the window's snapshot, which is every board event but the rare adoption. Only an adoption takes the lock, as before. The value
   only grows, so a window never misses an adoption that the event in its hand made.
2. **One write per pass.** Without the lock wait, the windows kept up, and the hub became CPU-bound on its two cores. It wrote one TLS
   record and one `write` syscall per frame: 3.9 million frames for 50 windows, about 1 syscall and 9–13 µs of CPU each. `Conn::cork`
   now makes `send` only queue a frame, and `Conn::uncork` flushes the queue. The live loop corks around one pass over the subscription
   queue, so a pass goes out in a few writes. A corked connection still writes whenever it holds 64 KiB (`CORK_LIMIT`), so the
   first frames of a long pass never wait for its end. Terminal frames and answers are sent before the pass, as they were before.

Step 1 alone, measured on a busy gmktec (load 3–17): drops fell from 45–50 to 9–28 of 50, but the hub used 26–43 CPU-seconds and
the applied rate fell to 3,100–4,300 events/s. That is why step 2 was added.

**Measured with `scripts/perf-hub-fanout.mjs` on gmktec**, release builds of `49806c58c` (before) and `49806c58c` plus the change
(after), each row before then after, in one window. No cargo, browser or test run was going. The load average was 2.8–6.9.

| Row (nodes, cards, windows, batch) | Applied events/s, before → after | Hub CPU | Hub peak RSS | Drops / 50 | Catch-up delay p50 / p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1, 2,000, legacy, 50 ms | 5,186 → 5,182 | 5.35 → 9.82 s | 67.4 → 86.1 MiB | 50 → 0 | 472 / 759 → 63 / 112 ms |
| 1, 2,000, modern, 50 ms | 5,186 → 5,186 | 6.04 → 8.20 s | 58.7 → 58.8 MiB | 50 → 0 | 445 / 939 → 56 / 84 ms |
| 1, 4,095, legacy, 10 ms | 5,178 → 5,172 | 5.97 → 10.70 s | 102.0 → 157.5 MiB | 50 → 0 | 500 / 781 → 44 / 102 ms |
| 1, 4,095, modern, 10 ms | 5,178 → 5,178 | 5.61 → 8.08 s | 77.9 → 78.6 MiB | 50 → 0 | 325 / 718 → 30 / 54 ms |
| 1, 2,000, modern raw readers, 50 ms | 5,187 → 5,187 | 5.34 → 8.14 s | 57.8 → 57.5 MiB | 50 → 0 | — |
| 100, 4,095 across 100 boards, modern raw readers, 10 ms | 4,953 → 5,180 | 9.97 → 10.07 s | 82.7 → 83.3 MiB | 48 → 0 | — |

The two legacy rows were run twice more right after (load 5.6–8.1): 0 drops, p95 91 and 106 ms (row 1), 109 and 110 ms (row 3).
An earlier build of the change without `CORK_LIMIT` (on `a6ae2619f`, load 2.7–8.6) gave p95 51–95 ms in the four rows that measure it.
Another run, during a non-Agora test job (load 10–15), still dropped no window. There the before side dropped 44–50 windows per row.

**Against the budget:**
- **Delivery to 50 windows is met.** No window dropped in any row. Every window ended on the final board.
- **The catch-up delay is met for modern windows:** p95 54–84 ms, within the 100 ms for a reported state change to reach every
  client. **Legacy windows sit at the edge:** p95 91–112 ms. A legacy window also gets its whole board again, at most once a
  second, so 50 legacy windows mean 50 board snapshots built and sent each second, beside the stream.
- **The rate holds.** The applied rate is the same or better in every row.
- **The cost of no drops is CPU.** The hub's CPU rose by 2–5 CPU-seconds per row, because it now delivers every event to every window:
  about 3.8–3.9 million frames a row, against 0.08–0.3 million before, when the windows were dropped. The legacy rows' RSS rose by
  19–56 MiB, probably from those board snapshots: the modern and raw rows did not rise. That is not measured apart, and it stays far
  under the 300 MB budget.

**Not changed:** ingest still holds the hub's lock for about 0.14 ms per event, mostly in the store's per-event WAL commit. On gmktec
that caps ingest near 7,000 events/s. Under heavy load from other work (load 14–21), the legacy 10 ms row applied only 3,450 events/s,
with a 7.5 s p95. No window dropped even then.

The harness was fixed in the same change. A child's last message could be lost when the child exited right after sending it, and the
run then hung. Now each child waits until its message has left, a child that ends fails the run instead of hanging it, and the run
logs its steps on stderr.

### What t-4538 left: the legacy windows' memory and slow windows (t-5189, 2026-12-09)

**Harness.** `scripts/perf-hub-fanout.mjs` now also does three things:
- **Soak.** `AGORA_FANOUT_SECONDS` offers the rate for that long.
- **Timeline.** Every `AGORA_FANOUT_TIMELINE_S` it samples the hub's RSS, windows dropped, `agora_hub_wal_uncopied_frames`, and the
  sizes of `hub.db` and its WAL. The readers keep catch-up delays as histograms per time bucket, so a soak's millions of delays stay cheap.
- **Slow windows.** `AGORA_FANOUT_SLOW` windows read through a token bucket in the reader, at most `AGORA_FANOUT_SLOW_KIBPS`. The
  socket is paused in between, so the TCP window fills and the hub's sends back up, as over a slow link. This is not `tc netem`, which
  needs root. Slow windows are reported apart.

**Build and conditions.** Release `agora` of `f8c4d2e5c`; agora-hub, -protocol and -core are unchanged through `12241499e`. The soak
ran on `f8c4d2e5c` plus t-5140 step C as pushed in `08f8827be`. Measured on gmktec, which was never quiet: non-Agora jobs (a Go
`-race` test run, a Kubernetes cluster, Docker) kept the load at 3.7–10.
- The memory runs and the first slow-window runs were at load 7–10, and their delays are not used.
- The delays below come from a second session at load 4–8.
- A row's first run after the machine sat idle was slow twice: ingest took 0.19 ms per event against 0.145, saturated, and the delay
  climbed to 2.2 s in 60 s. The same row run warm, between other runs, gave p50/p95 29/50 and 30/58 ms. So that is a cold start, not
  a finding.

**The legacy windows' memory.** Hub RSS by window count; the 0-window row is the hub alone. In each cell, the peak and the last
sample after the load are within 5 MiB of each other: glibc keeps what it freed.

| Row (cards, windows' kind) | 0 | 10 | 25 | 50 | 50, two more runs |
| --- | ---: | ---: | ---: | ---: | ---: |
| 2,000, legacy, 50 ms | 41.0 | 66.0 | 65.4 | 90.5 | 87.1, 79.9 MiB |
| 2,000, modern, 50 ms | 41.0 | 48.6 | 52.6 | 59.3 | 59.4, 59.4 MiB |
| 4,095, legacy, 10 ms | 44.1 | 88.8 | 112.0 | 133.0 | 141.9, 138.0 MiB |
| 4,095, modern, 10 ms | 44.2 | 59.2 | 66.6 | 79.6 | 79.5, 79.2 MiB |

The legacy rows' extra over modern at 50 windows:
- **Size.** 20–31 MiB at 2,000 cards and 53–62 MiB at 4,095. That is about 1.2 MiB per legacy window at 4,095 cards, against
  0.7 MiB for a modern one.
- **It scales with the board.** The extra roughly doubles with the cards.

**Where the extra goes**, read from `server/client.rs` and sized where it can be:
- **Each legacy window's own `LegacyTasks.review`** (client.rs:859): the id of every local-board card the window was shown, in
  `BTreeMap`/`BTreeSet`. Measured with a counting allocator over the same std types and the rows' ids: **53.5 bytes per card** requested,
  before malloc's rounding. That is 0.21 MiB per window at 4,095 cards, and 10.5 MiB for 50 windows: about a fifth of the extra.
- **The once-a-second refresh, copied per window.** The refresh is built once and shared (`Hub::keep_legacy_refresh`), but each window
  sent `refresh.snapshot.clone()` (since t-5298 it sends the refresh's one encoded frame; [below](#a-refresh-encoded-once-for-every-window-t-5298-2026-12-10)). The snapshot was 114 KiB at 2,000 cards and 237–256 KiB at 4,095, and a legacy window got 15–18 of
  them during the load. That is 5.6 and 12 MiB of copies per round of 50 windows; they are freed, but the peak stays in the process.
- **The rest is not attributed**: about 30–40 MiB at 4,095 cards. It is probably send queues of windows behind on those snapshots,
  and the allocator's fragmentation. The two measured parts are bounded per window and per card. Nothing grew after the load.

Still far under the 300 MB budget.

**The legacy windows' delay** (2-minute rows, load 7.2–7.8; the earlier session's rows at load 4–6 in brackets):

| Row (cards, windows' kind) | Applied events/s | Catch-up p50 / p95 / max | Drops / 50 |
| --- | ---: | ---: | ---: |
| 2,000, legacy, 50 ms | 5,170 | 55.9 / 104.3 / 202 ms (54.9 / 89.6) | 0 |
| 2,000, modern, 50 ms | 5,187 | 53.0 / 78.5 / 143 ms (53.6 / 75.1) | 0 |
| 4,095, legacy, 10 ms | 5,170 | 34.2 / 96.6 / 236 ms (32.8 / 86.6) | 0 |
| 4,095, modern, 10 ms | 5,177 | 33.7 / 63.6 / 203 ms (27.6 / 48.9) | 0 |

Legacy windows stay at the edge of the 100 ms budget, as in t-4538: their p95 is 15–40 ms above the modern rows', and crosses
100 ms at load 7. The median is the same. The difference is in the tail: the whole-board snapshot each legacy window gets about once
a second (14 of them in 2 minutes here).

**Slow windows.** Row 4 (4,095 cards, modern, 10 ms batches) for 60 s at 5,200 events/s.

| Slow windows | Applied events/s | Dropped: slow / others | First drop | Full-speed windows' p50 / p95 / max | Slow windows' p50 / p95 | Hub peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| none (control, warm) | 5,197–5,201 | — / 0 | — | 29 / 50–58 / 112–209 ms | — | 76.8–77.9 MiB |
| 5 at 256 KiB/s | 5,201 | 5 / 0 | 28.7 s | 29 / 54 / 159 ms | 9.7 / 19.0 s | 80.7 MiB |
| 10 at 256 KiB/s | 5,201 | 10 / 0 | 28.8 s | 28 / 52 / 120 ms | 9.8 / 19.2 s | 82.2 MiB |
| 5 at 1 MiB/s | 5,201 | 0 / 0 | — | 28 / 50 / 180 ms | 28 / 49 ms | 76.6–77.2 MiB |

- **A slow window does not hold up the others.** The full-speed windows' delay is the control's, within the 100 ms budget. No
  full-speed window was dropped.
- **Only the slow windows are dropped,** about 29 s in (below). Each recovered by its cursor and a snapshot, and every window ended on
  the final board.
- **The hub's memory stays bounded per slow window:** +0.4–0.9 MiB each, flat after the drops.
- **A window at 1 MiB/s keeps up.** A full-speed window read 401 KiB/s in this row. The earlier session's runs at load 7–10 dropped
  the same windows and no others.

**When a slow window is let go.** The rule counts events, not time or bytes: each window's subscription is a channel of
`SUBSCRIBER_BUFFER` (1,024) events, and ingest's `try_send` drops the window when it is full (`hub/stream.rs`), never waiting for it.
At 5,200 events/s that is 0.2 s of events. But the channel fills only once the hub's write to the window blocks, and in front of it
sit the two kernel socket buffers, which Linux grows on its own: 4,094 KiB on the hub's side (`tcp_wmem`'s maximum) and 1,282 KiB on
the window's, 5.3 MB in all. The run explains itself with those numbers:
- **The drop.** The window fell behind by 401 − 215 ≈ 185 KiB/s, so the buffers were full after about 29 s: dropped at 28.7–30.5 s.
- **The close.** The window still read what the buffers held, 5.3 MB at 256 KiB/s, about 21 s. Its connection closed 17–25 s after the
  drop, at 46–55 s, and its delay peaked at 19–21 s.

So 29 s is the rule working as written, and the gap is what it does not see: a window may be as far behind as the socket buffers hold,
about 5.3 MB ÷ its read rate, before the hub notices. A window that reads only a little slower than the stream is never dropped for
minutes, and is up to about 13–20 s stale all that time. Bounding that from the hub was measured in t-5252 and not built
([below](#a-slow-windows-staleness-from-the-hub-measured-not-built-t-5252-2026-12-09)).

**How to run these rows.** A row's first run after the machine sat idle ran slow twice (above), so run the control after a warm-up
run, as the second session did.

**Soak: 30 minutes of row 2** (2,000 cards, 50 modern windows, 50 ms batches) at 5,200 events/s, with t-5140 step C (`08f8827be`):
9.36 million events, sampled every 10 s, load 6–18 (mean 10).

| Over 30 minutes | At 0 s | At 3 min | At 30 min | Bound |
| --- | ---: | ---: | ---: | --- |
| Hub RSS | 56.3 MiB | 59.1 MiB | 59.9 MiB | flat after the first minutes |
| Windows dropped | 0 | 0 | 0 | — |
| `hub.db-wal` | 32.2 MiB | 32.2 MiB | 35.2 MiB | at most 35.2 MiB in all 180 samples |
| `agora_hub_wal_uncopied_frames` | 0 | 0 | 0 | 0, or 4 in five samples; no `store.wal_stuck` |
| `hub.db` | 0.6 MiB | 101 MiB | 1,041 MiB | 0.58 MiB/s: the events themselves, as before step C |
| Catch-up p50 / p95, per 10 s | 33 / 61 ms | 32 / 57 ms | 35 / 72 ms | p95 56–78 ms; three buckets 108–165 ms at load 16–18 |

Over the whole run: catch-up p50/p95/max 36/72/377 ms, ingest 0.078 ms per event with no lock wait, all 50 windows on the final
board. **Nothing grows without bound**, so rows 3 and 4 were not soaked as well.

The first build of step C was what this timeline caught: its WAL grew about 85 MiB/s and never started over (764 MiB after 9 s,
against a flat 4 MiB before the change). See [the t-5140 section](#the-hubs-wal-checkpoint-off-its-lock-t-5140-2026-12-09).

### A slow window's staleness from the hub: measured, not built (t-5252, 2026-12-09)

t-5189 left a slow window up to 13–20 s stale before the hub drops it (above). t-5252 measured ways to bound that from the hub's side,
in an experiment build that is not on main: row 2 of `scripts/perf-hub-fanout.mjs` on blackview (50 modern windows, 60 s at 5,200
events/s, the CPUs pinned as in t-5189), in one quiet window.
- **Slow windows:** 2 of the 50 read at 256 KiB/s.
- **Phones:** 2 of the 50 read through a relay of their own: 100 ms each way, 1 MiB/s, which keeps up with the ~400 KiB/s stream.

The options:
- **(a) A 256 KiB send buffer** for windows: a slow window dropped at 10–14 s, showing events 5.3 s old. But the buffer caps a
  window's rate at its size ÷ the round trip: 1.28 MiB/s at 200 ms, 512 KiB/s at 500 ms, close to the stream on a poor mobile link.
- **(b) A rule on the age of the oldest queued event**, on today's channel: it never fires. Once the hub's write blocks, the
  1,024-event channel (0.2 s) fills first.
- **(c) `TCP_NOTSENT_LOWAT` alone** (128 or 32 KiB): it drops full-speed windows (9–14 per run, their p95 up to 1.7 s). The kernel's
  buffer was their cushion for ordinary jitter.
- **(d) `TCP_NOTSENT_LOWAT` 128 KiB, a longer channel and a 5 s age rule:** measured below.

| Row 2, 60 s | Slow windows dropped at | Oldest event a slow window showed | Full-speed p95 / max | Phones dropped | Hub RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| Today (1,024 events) | 32.4 s | 20.2 s | 62 / 335 ms | 0 of 2 (p50/p95 143/218 ms) | 59 MiB |
| (d), 8,192 events (1.6 s) | 7.5 s | 8.3 s | 67 / 520 ms | 2 of 2 (at 4.1 and 58.6 s) | 74 MiB |
| (d), 32,768 events (6.3 s) | 19.0 s | 10.5 s | 89 / 614 ms | 1 of 2 (at 35.4 s) | 124 MiB |

(d) roughly halves a slow window's staleness. It costs 0.3–1.3 MiB per window, some of the full-speed tail, and the phones, which
keep up today. They were dropped by the channel overflowing while the low-water mark held the socket back; the age rule fired only
twice in all the runs.

Most of what a slow window shows late sits in its own receive buffer: 1.3 MiB, about 5 s at 256 KiB/s. The hub cannot reach that.
So nothing was changed in the hub. Today's rule (drop on a full channel, about 30 s for a window 185 KiB/s behind) stays the hard
bound. Instead, the window marks itself as behind (t-5406, `apps/web/src/net/behind.ts`): every 2 s it pings the hub with a nonce of
its own. The hub answers at once, but on the same connection, so the answer arrives only after everything already queued for the
window. A round trip of 3 s or more, or a ping that long unanswered, shows "Catching up" in the top bar, until a round trip comes back
under 1.5 s. Event times are not used: they are each machine's clock, and a machine that comes back sends old events by design. It
needs no protocol change, and it covers every cause: the hub's buffer, the window's own, and the network. Phones and hidden pages do
not measure it.

### Board freshness on a slow phone connection (t-13668, 2026-12-23)

On blackview Linux at `604cf63e6`, a release hub and node served the production web build to headless Chromium.
Each run used a new home, one project, 39 idle fake terminal agents and one writer using `agora_fake_agent::flood`.
The writer ran at the rate its terminal accepted. Four agents took turns adding one task per second to the same
board for 90 seconds after a seed task. Both windows showed the board throughout. No terminal pane was open.

The desktop window was 1440 × 900 on loopback. The second window was a separate Chromium browser at 390 × 844,
with 6× CPU slowdown. After sign-in and first load, a loopback TCP relay limited each direction to 1 Mbit/s
and added 100 ms each way. Times run from sending the local task creation call to the first animation frame
that saw the new total in the board's column counters. This includes the call and rendering up to that frame,
but excludes physical display latency. Each cell gives median / p95 / maximum in milliseconds.

| Run order | Desktop | Phone | Writer MB/s | Hub PSS at start / peak / end, MiB |
| --- | ---: | ---: | ---: | ---: |
| 1 | 105 / 149 / 161 | — | 84.5 | 33.5 / 34.6 / 34.6 |
| 2 | 103 / 154 / 183 | 249 / 306 / 327 | 78.7 | 36.5 / 37.4 / 37.4 |
| 3 | 115 / 167 / 180 | 266 / 385 / 456 | 54.6 | 36.2 / 37.0 / 31.7 |
| 4 | 99 / 160 / 177 | — | 77.3 | 32.9 / 33.8 / 33.7 |

Every count arrived before the next change. The phone caught up with the final change in 204 and 302 ms.
Neither slow connection closed. Desktop p95 ranged from 149 to 160 ms alone and 154 to 167 ms with the phone.
The ranges overlap. The writer's throughput varied, and other Git processes ran during the third pass, so
these four runs cannot isolate a small cost to the desktop.

The table uses once-a-second samples of the hub's proportional resident memory from before the writer started
through the end of the load. Peak growth was at most 1.1 MiB in each run. The hub ended the paired runs with
the same 19 open descriptors it started with. The phone's relay delivered only 2.0 and 2.1 kbit/s on average.
Heavy terminal output stayed off the board connection. This workload left room on the link and cannot bound
the delay when the event stream itself exceeds the reader's bandwidth, as in t-5189.

### Bounding a slow window's staleness: the proposal (t-6736, 2026-12-13)

**Status.** A proposal with numbers, for agent-224 to decide whether to build. Nothing in the hub is changed. It consolidates what t-5189 and
t-5252 measured, adds a model that reproduces both measurements, and prices the options on the windows that are not slow. The one row it
does not have is owed (below).

**What is bounded today, and what is not.** A window is dropped when its 1,024-event channel fills, and the channel fills only once
the hub's write to the window blocks. In front of the channel sit two kernel buffers: the hub's send buffer `H` (4,094 KiB, the autotuned
maximum of `tcp_wmem`) and the window's receive buffer `W` (1,282 KiB, measured). A window that reads at `ρ` KiB/s while the stream runs at
`λ` (401 KiB/s in row 2 of `scripts/perf-hub-fanout.mjs`) therefore shows events up to

- **stale ≈ (H + W) ÷ ρ** once the buffers are full, and
- is dropped about **(H + W) ÷ (λ − ρ)** after it started falling behind (never, in a run, once ρ is within a few percent of λ).

The model against the two measured rows: today, ρ = 215 KiB/s measured (the bucket's 256): predicted 25 s stale and a drop at 29 s,
measured 19–21 s and 28.7 s. With `H` = 256 KiB (t-5252 option (a), ρ = 256): predicted 6.0 s stale and a drop at 11 s, measured
5.3 s and 10–14 s.

| Hub send buffer `H` | stale at ρ = 128 / 256 / 350 KiB/s | dropped after, at ρ = 128 / 256 / 350 |
| --- | --- | --- |
| today (4,094 KiB, autotuned) | 42 / 21 / 15 s | 20 / 37 / 105 s |
| 1 MiB | 18 / 9.0 / 6.6 s | 8 / 16 / 45 s |
| 512 KiB | 14 / 7.0 / 5.1 s | 7 / 12 / 35 s |
| 256 KiB | 12 / 6.0 / 4.4 s | 6 / 11 / 30 s |

`W` is the floor: 1,282 KiB ÷ ρ (5 s at 256 KiB/s, 3.7 s at 350) is in the window's own kernel and out of the hub's reach under every
option below. That is what the window's "Catching up" mark (t-5406, `net/behind.ts`) covers, by a round trip on the same connection.

**Option 1: a smaller send buffer for window sockets** (`SO_SNDBUF`, set on the accepted socket once the peer is a window; setting it
turns the kernel's autotuning off for that socket).

- **What it buys:** the staleness above, so 3 to 5 times less for a slow window at 1 MiB or 512 KiB, and a window that never catches
  up is let go sooner.
- **What it costs normal windows: a rate cap of `H` ÷ round trip.** The hub's send window can never exceed `H`.

| `H` | cap at 50 ms | 200 ms | 500 ms | round trip at which the cap is below the stream (401 KiB/s) |
| --- | ---: | ---: | ---: | ---: |
| 1 MiB | 20 MiB/s | 5.0 MiB/s | 2.0 MiB/s | 2.6 s |
| 512 KiB | 10 MiB/s | 2.5 MiB/s | 1.0 MiB/s | 1.3 s |
| 256 KiB | 5.0 MiB/s | 1.25 MiB/s | 0.5 MiB/s | 0.64 s |

  A window on the LAN, a VPN or a phone over a good mobile link (50 to 200 ms) is far inside every row. The loss shows only above half a
  second round trip, and at 256 KiB there. Row 2's stream is a stress rate (5,200 board events a second to 50 windows); a normal window's
  stream is far below it, so the cap is further away than the table says.
- **Memory:** it goes down, not up: at most `H` per window in the kernel instead of 4 MiB; the hub's own heap is unchanged.
- **Measured so far:** 256 KiB, in t-5252: slow windows dropped at 10 to 14 s with the oldest event 5.3 s; that section reports no
  figure for the full-speed windows under it. **Not measured: phones through a relay (200 ms, 1 MiB/s) and the full-speed windows' tail with 512 KiB or 1 MiB.**
  That is the row owed before a build.

**Option 2: an age rule on the queued events** (drop and re-snapshot a window whose oldest queued event is older than N seconds).

- **On today's channel it never fires** (t-5252 (b)): once the hub's write blocks, the 1,024-event channel (0.2 s of events) fills first.
  An age rule is only reachable with a longer channel.
- **With a longer channel** (t-5252 (d), measured): 8,192 events, a 5 s rule and `TCP_NOTSENT_LOWAT` of 128 KiB halved the staleness (slow
  windows dropped at 7.5 s, oldest event 8.3 s) but dropped both phones that keep up today, took full-speed windows' max from 335 to
  520 ms and cost the hub 74 MiB against 59 MiB. At 32,768 events: 124 MiB. The cost to normal windows is memory and a worse tail, which
  is what the table of option 1 does not have.
- **A rule that needs the event's age** also needs a clock the hub can trust for it. Event times are each machine's clock, and a machine
  that comes back sends old events by design (t-5406's reason for not using them), so the age would have to be the time spent in the
  queue, which the channel does not record today.

**Recommendation: option 1, at 1 MiB, and not before the owed row.** It is the cheapest and the one whose cost is a bound a normal window
never reaches; option 2 buys less, costs memory and phones, and needs a new field. At 1 MiB a slow window is shown 6.6 to 18 s late where
today it is 15 to 42, which is under half of today's, with `W` still there. If the staleness is not hurting anyone, the honest
choice is to build nothing: the window already says "Catching up", and the harm needs a window that reads slower than the stream for a long time.

**The row owed, if built (a perf window, quiet machine):** row 2 of `scripts/perf-hub-fanout.mjs`, 60 s, with 2 slow windows at 256 KiB/s
and 2 phones through a relay (100 ms each way, 1 MiB/s), for `H` = 1 MiB and 512 KiB against today's build, 3 runs each. The gate: no
phone dropped, the full-speed windows' p95 within 10 ms of today's, a slow window's oldest event under the table's figure. The experiment
build is a one-line `setsockopt` on the accepted window socket, which is not on main.

### The hub's WAL checkpoint off its lock (t-5140, 2026-12-09)

**Where ingest's time went.** `crates/agora-hub/tests/ingest_measure.rs` ingests 20,000 writable board changes. The hub folds each and
publishes it to a draining subscriber, with the store on disk (ext4, blackview, release, 3 runs):
- `Hub::ingest` held the lock for 113 µs per event on average (p50 41 µs). The store's append alone took 98–104 µs (p50 30 µs), so the
  store was about 90 % of the time.
- Most of that was the tail. With SQLite's automatic checkpoint, the commit that takes the write-ahead log past 1,000 pages copies the
  log into the database file and syncs it, inside that commit, under the hub's lock. Each event's commit writes about 4 pages (16.8 KB:
  `events`, its unique index, `sqlite_sequence`, `producers`), so a checkpoint came every ~245 events. Without it, the append was
  42–44 µs.
- Committing per 2, 4, 8 and 16 events would give 52–66, 35, 23–30 and 16–17 µs per event: the next step (group commit, t-5140 A),
  designed and reviewed separately.

**What changed.** A thread with a connection of its own (`agora-hub::checkpoint`) runs `PRAGMA wal_checkpoint(PASSIVE)` every
250 ms, off the hub's lock. It never waits for a writer and never blocks one, and it copies nearly all of the log.

SQLite starts a log over only when a writer begins on a log copied whole, and a node's steady commits always land during the thread's
pass: with that pass alone, agent-28 measured 764 MiB in 9 s at 5,200 events/s on gmktec. So when a pass finds the log past 8,192
frames (32 MiB) with frames it could not copy, the thread runs one more pass with the hub's store held. No commit lands during it, it
copies only what came in since the first pass, and the hub's next commit starts the log over. An idle log copied whole is not held
again.

The hub's commits also keep SQLite's own checkpoint at 8,192 frames instead of 1,000, for a thread that is starved or stopped. That
alone was the first version, and it lost a race: SQLite lets one checkpoint run at a time, and a commit's that found the thread's pass in
progress did nothing. On CI's slow runner the log's file reached 22.7 MB against a test's 8 MiB bound. `checkpoint::tests` checks the
held pass without timing (the next commit starts the log over), that an idle log is not held again, and a steady writer against the
same writer checkpointed by the thread's unheld passes alone (under 40 MiB against past 100 MiB).

A clean stop runs a last `TRUNCATE` after the runtime's last commit. A command that opens the file for a moment keeps SQLite's
defaults. `agora_hub_wal_uncopied_frames` shows what the thread's last pass could not copy (0 when healthy). Past 25,600 frames
(100 MiB), the hub logs `store.wal_stuck` once a minute; a long log that was copied whole is not stuck. The only long reader today is a
standby's snapshot (`replica::make_snapshot`, one read), during which a checkpoint cannot finish past it.

**Before and after on blackview** (`ingest_measure`, 100,000 events per row, the rows run in turn, 2 runs in a quiet window):

| `Hub::ingest`, the lock held | mean | p50 | p95 | p99 | calls over 1 ms | events/s | the log's file at its peak |
|---|---|---|---|---|---|---|---|
| SQLite's checkpoint at 1,000 pages in the commits (before) | 118–126 µs | 41 µs | 70 µs | 112 µs | 822 | 7,900–8,500 | 4 MiB |
| the thread, and the commits' at 8,192 frames | 63–70 µs | 42 µs | 61–64 µs | 77–78 µs | 94–96 | 14,200–15,800 | 43–46 MiB |
| the same, with the held pass (3 runs, alternating with the row above: 62.6–66.1 µs, p99 76.9–81.6, max 47–104 ms) | 62.5–63.1 µs | 42–43 µs | 60–61 µs | 74–77 µs | 92–94 | 15,850–16,000 | 43–44 MiB |

The mean nearly halves, the rate nearly doubles, the p99 falls by a third, the median stays, and calls over 1 ms are about 9 times
fewer. A few calls still take 50–660 ms in both builds: the disk's syncs, not the copy. The log's file now peaks a little above its
8,192-frame bound, most likely because a commit's checkpoint that finds the thread's in progress waits for the next commit. The held pass
costs nothing measurable here: its max per call was 42–63 ms against 47–104 ms without it.

**On gmktec** (agent-28, `perf-hub-fanout.mjs`): in the t-803 rows the applied rate stayed at the offered rate or a little above it, the
catch-up p50 fell by about a third in rows 1–4, and no window dropped. A 30-minute row-2 soak at 5,200 events/s held the log's file
flat at 32.2–35.2 MiB, with no uncopied frames to speak of (0, and 4 in five samples), no `store.wal_stuck`, an RSS flat at about 60
MiB, no drops and a catch-up p50/p95 of 36/72 ms. So the log's file is bounded at about the commits' bound: about 46 MiB on blackview
and 36 on gmktec at 5,200 events/s.

**Durability.** It is still what `synchronous=NORMAL` gives. A commit is not synced; the log is synced when it is checkpointed. An event
the hub acknowledged survives a crash of the hub. A power loss or an OS crash can lose what was written since the last checkpoint, and
a node does not replay events the hub acknowledged (it resyncs from a snapshot, ADR-0054).
- **Before:** that window lasted until the log passed 1,000 pages: about 245 events, or never while the hub was quiet.
- **Now:** at most 250 ms (`checkpoint::EVERY`), at any rate. At the measured 17,000 events/s, that is about 4,000 events.
- **With a standby connected:** the acknowledgement also waits for the standby's copy, as before.

Tests:
- Below the commits' bound a commit does not checkpoint, and a stop empties the log.
- The thread checkpoints on its own.
- An export, a backup and a standby's snapshot taken with the events only in the log hold all of them.

### A refresh encoded once for every window (t-5298, 2026-12-10)

**What changed.** A legacy window's once-a-second refresh (`LegacyRefresh`, shared through `Hub::keep_legacy_refresh`) now holds the
snapshot as the frame every window sends, encoded once (`frame`; `None` past a frame's limit, which ends the window as an unsendable
frame did). Each window sends those bytes with `Conn::send_encoded`. Before, each window cloned the 114–256 KiB snapshot, built a
`Frame` of it and encoded that again. One copy per window is left, and it is not the hub's to remove: tungstenite 0.24's
`Message::Binary` owns its `Vec<u8>`, and tungstenite copies the payload again into each connection's write buffer. The test
`windows_sent_one_refresh_send_one_encoding_of_it` checks that two windows of one refresh send the same allocation (`Arc::ptr_eq`, the
same bytes), which decode to the snapshot.

**Measured** (gmktec, `perf-hub-fanout.mjs` rows 2, 4 and 6 with `AGORA_FANOUT_LEGACY_HALF=1`: 50 windows, the odd 25 legacy; release
`agora` of `a487b0b2c` before and the same with the change after; 13 runs in turns). gmktec was not quiet: other work came in bursts.
Only rows where the cores outside the run were under 15 % busy are counted: 4 runs before, and 2–3 after, by row. Load 4–13.

| Row | Build | Hub peak RSS | Hub CPU | Catch-up p50 / p95, modern windows | The same, legacy windows | Drops |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 2: 2,000 cards, 50 ms | before | 68.5–73.5 MiB | 7.9–8.1 s | 31.7–32.3 / 59.3–60.8 ms | 31.9–32.7 / 60.4–62.1 ms | 0 |
| | after | 69.4–71.9 MiB | 8.3 s | 32.6–32.9 / 58.6–60.9 ms | 33.0–33.3 / 58.8–60.8 ms | 0 |
| 4: 4,095 cards, 10 ms | before | 113–125 MiB | 9.2–9.5 s | 17.9–18.1 / 40.7–43.6 ms | 18.2–18.7 / 46.2–47.9 ms | 0 |
| | after | 118–126 MiB | 9.3–9.5 s | 17.5–18.1 / 39.7–42.8 ms | 18.0–18.6 / 45.4–48.7 ms | 0 |
| 6: 100 nodes, raw, 10 ms | before | 97–104 MiB | 11.0–11.5 s | — | — | 0 |
| | after | 99–101 MiB | 10.9–11.3 s | — | — | 0 |

Every counted run applied 5,183–5,194 events/s of the 5,199 offered, and every window ended on the same board. A legacy window got 14
snapshots in each row.

**No change outside the noise**, in memory, CPU or delay. The copies were freed at once, so they never set the peak, and
copying and encoding 6 MB a second (25 windows × 237 KiB) is a few milliseconds of a core. The legacy windows' p95 stays 4–6 ms
above the modern ones' in row 4. That tail is what each window is sent, not how it is built: every legacy window still gets the
whole board, encrypted and written for it alone. The lever is still the one in `follow-ups.md`: legacy windows going away.

Runs at load 13–19, when the other cores were 55–88 % busy, put either build's p95 at 93–552 ms. Those runs are not counted.

`perf-hub-fanout.mjs`: `AGORA_FANOUT_LEGACY_HALF=1` subscribes every odd window as a legacy one, and reports their delays apart as
`legacyHalf`.

### Hub delivery to 50 windows on the 0.3.86 tip (t-10801, 2026-12-18)

**Measured** on blackview with `perf-hub-fanout.mjs`, a release `agora` of `8a38b0a38` (no hub change since). The hub was pinned to
CPUs 2,4, the producer to 6, the readers to 8,10,0 and the run's main process to 11. That leaves no physical core free: 11 shares a
core with the readers' 10, and everything else on the machine runs on the hub's siblings 3 and 5, so the numbers are not like for like
with gmktec's. Six runs of rows 1–4 and of row 2 with half its windows legacy (`AGORA_FANOUT_LEGACY_HALF=1`): three by agent-248
(21:05–21:15 UTC) and three by agent-279 in a perf window (21:45–21:51 UTC); rows 5 and 6 (raw readers) in all six. Each row is put
in a band by how busy the cores outside the run were (`otherCpusBusy`): quiet up to 31 %, moderate 33–44 %. Six rows at 53–85 %
(one of them during a stopped cargo build) are left out; the four of them that measure delay had a p95 of 166–327 ms.

| Row (nodes, cards, windows, batch) | Quiet: runs, catch-up p95 | Moderate: runs, catch-up p95 | p50, both | Hub peak RSS |
| --- | ---: | ---: | ---: | ---: |
| 1, 2,000, legacy, 50 ms | 3: 72–93 ms | 3: 102–341 ms | 38–47 ms | 79–92 MiB |
| 2, 2,000, modern, 50 ms | 3: 72–91 ms | 2: 101–117 ms | 37–41 ms | 62 MiB |
| 2, half legacy: the modern half / the legacy half | 4: 77–94 / 77–93 ms | — | 39–42 ms | 76–85 MiB |
| 3, 4,095, legacy, 10 ms | 2: 113–349 ms | 4: 117–176 ms | 24–32 ms | 150–175 MiB |
| 4, 4,095, modern, 10 ms | 4: 61–76 ms | 1: 74 ms | 20–22 ms | 82–83 MiB |
| 5, 2,000, raw readers, 50 ms | 2 | — | — | 62 MiB |
| 6, 100 nodes, 4,095 across 100 boards, raw readers, 10 ms | 1 | 1 | — | 88–89 MiB |

Every row of every run, in any band: 0 windows dropped, all 50 ended on the final board, 5,070–5,194 events/s applied of the 5,200
offered, hub peak RSS at most 175 MiB.

**Against ADR-0022** (100 nodes, 50 windows, 5,000 events/s, at most 300 MB, a state change in every client within 100 ms):
- **Met:** delivery, rate and memory, in every row, row 6's 100 nodes included. Row 6 measures no delay: its readers are raw.
- **Met on a quiet machine,** for modern windows (p95 61–91 ms), for a legacy half beside a modern one (77–93 ms), and for 50 legacy
  windows at 2,000 cards (72–93 ms).
- **Not met by 50 legacy windows at 4,095 cards:** p95 113–349 ms in all six runs. Each legacy window gets the whole board (237 KiB at
  4,095 cards, 114 KiB at 2,000) about once a second during churn, and the hub encrypts and writes it for each window: 11.6 MB a second
  at 4,095 cards, on two cores. With half the windows legacy, both halves have the same p95: the cost is the hub's CPU, shared by every
  window.
- **At the edge under moderate load:** with a third of the other cores busy, the 2,000-card rows pass 100 ms for modern windows too
  (101–117 ms). gmktec measured that row at 59–84 ms in t-4538.

**Who is a legacy window.** A legacy window is a client that subscribes without `local_review_boards`. Only two clients subscribe, the
web window (which the hub serves and the desktop app wraps) and the TUI. Both set it since v0.3.53 (2026-12-04), so a legacy window is
a client older than 0.3.53. The miss needs dozens of them on one hub at a stress rate (5,200 board events a second).

**Decided: nothing is built for it** (agent-224, 2026-12-19). The miss ends with the pre-0.3.53 clients; the alternatives were a legacy
refresh every 5 s instead of every second (a removed card shown up to 5 s on an old client) and refusing such clients (an ADR). The
line in `follow-ups.md` is closed.

Files: `~/.cache/agt-shared-t10801/` on blackview (each run's JSON and log, and the scripts with the pinning).

### Measured on macOS and Windows (2026-11-25, `0b7295d1`)

Release `agora-bench` (`footprint`, `history`, `run --secs 2`) run on two real machines: Apple M4 (10 cores, 24 GB, macOS 27.2.1,
`/bin/sh`) and Windows 11 (WHITE, 32 CPUs, 126 GB, Git Bash `sh` on `PATH` through ConPTY). The `footprint` figures are one run
each per OS: a first, cold run with 50 terminals, then a warm run with 10.

| Metric | macOS (50 cold / 10 warm) | Windows 11 (50 cold / 10 warm) | Budget | Note |
| --- | --- | --- | --- | --- |
| Node base memory | 11.27 / 11.23 MB | 9.67 / 9.48 MB | ≤ 50 MB | ok on both |
| Memory per idle terminal | 0.17 / 0.19 MB | 2.08 / 2.14 MB | ≤ 10 MB | ok on both (on Windows probably the ConPTY host's own memory: a guess, not measured apart) |
| Memory per busy terminal | 4.19 / 4.22 MB | 4.05 / 4.07 MB | ≤ 10 MB | ok on both |
| Idle CPU | 0.16 / 0.05% | 0.00 / 0.00% | ≤ 1% | ok on both |
| Node cold start | 51 / 42 ms | 2 760 / 197 ms | ≤ 200 ms | Windows over budget cold (2 760 ms), at the limit warm (197 ms); warm time is mostly serial `git.exe` spawns in `discover_checkout` (about 50 ms each on WHITE). Since 2026-11-30 the identity queries run side by side with the root query when the project folder is the root: warm 65–79 ms, median 71 ms (7 runs of `footprint --terminals 2`; before, 92–153 ms, median 100 ms, with the two identity queries already side by side). The first start after a boot (2 760 ms) is not measured again |
| Keystroke → echo, same machine (p95) | 0.10 / 0.07 ms | 18.21 / 17.45 ms | ≤ 16 ms | Windows over budget, likely from the Windows timer tick (~15.6 ms) in ConPTY and MSYS2 `sh`, not measured apart; Agora's terminal path does not poll, but `pty-vt-throughput` on Windows is also far below macOS (13.2 against 164 MB/s) |
| History snapshot after switching (same conn, p95) | 10.23 ms (no history: 0.28 ms) | 6.86 ms (no history: 0.36 ms) | ≤ 150 ms | ok on both; new conn per sub: macOS 2.35 ms, Windows 7.43 ms |
| `channel-throughput` | 1 707 MB/s (p95 704 µs) | 1 345 MB/s (p95 937 µs) | — | — |
| `pty-vt-throughput` | 164 MB/s (p95 6.0 µs) | 13.2 MB/s (p95 76.6 µs) | — | — |
| `terminals-20` | 177 MB/s (p95 46.6 µs) | 18.5 MB/s (p95 166 µs) | — | — |

The two Windows misses (node cold start, keystroke echo) are not accepted as the new budget (ADR-0022: never relaxed silently); they
are tracked on #1150.

Not measured yet: process start (exec) in the cold-start figure. Real-browser frame times with many panes (M1.3) are in "Many panes
in a real browser" below.

### Measured on macOS for 0.3.86 (2026-12-18, `02a01fe08`, t-10810)

One real machine: Apple M4 (10 cores, 24 GB, macOS 27.2.1), the `release-lto` build of the tip (the profile the published binary uses),
Google Chrome 1440 × 900 headless for the window steps. Not a quiet machine: load average about 2.9 from the person's own apps (a
browser, the window server) during the run, so read the figures as an upper bound. Every budget holds.

| Metric | Result | Budget |
| --- | --- | --- |
| Binary with the web build | 35,110,736 bytes (35.1 MB) | ≤ 40 MB on macOS |
| Node cold start (`agora-bench footprint`, 50 terminals, 3 runs; warm 10 terminals) | 71 to 92 ms (warm 71 ms) | ≤ 200 ms |
| Node base memory | 20.1 to 20.3 MB (warm 20.3) | ≤ 50 MB |
| Memory per idle / busy terminal | 0.17 / 4.17 to 4.19 MB | ≤ 10 MB |
| Idle CPU | 0.25 to 0.28 % (warm 0.12 %) | ≤ 1 % |
| Keystroke → echo, node on the same machine (`footprint`) | 0.07 to 0.08 ms | ≤ 16 ms |
| Hub start to its first HTTPS answer (`scripts/perf-hub-start.py`, an empty hub, 7 rounds) | new hub dir: median 97 ms (68 to 102); existing dir: median 77 ms (48 to 88) | ≤ 500 ms |
| Frames with 1, 4 and 6 panes flooding (`perf-panes.mjs`, 4 and 8 MB per pane, 5 runs) | p95 16.7 to 16.8 ms; at most 1 frame of about 60 over 33 ms, none over 50 ms; no long task; 6 to 41 MB/s together | steady 60 fps, no task > 50 ms |
| Key → echo drawn, 4 panes on screen, the other three quiet (`PERF_ECHO_PANES=4`, 2 runs) | p50 34 ms, p95 36 ms, max 37 ms | p95 ≤ 16 ms + headless frame pacing |
| Same, while the other three flood | p50 29 to 31 ms, p95 36 to 37 ms, max 44 ms | same |
| Key → echo drawn, 6 panes, the other five quiet (3 runs) | p50 34 ms, p95 36 ms, max 36 ms | same |
| Same, while the other five flood (5 of 5 still flooding at the end, 2 runs at 8 MB per pane) | p50 30 ms, p95 40 to 44 ms, max 46 to 48 ms | same |
| Window first load, cold (`scripts/perf-first-load.mjs`, 7 rounds, CPU ×1 / ×4) | first drawn element 110 / 350 ms; FCP 120 / 368 ms; LCP 148 / 468 ms | ≤ 1.5 s |
| Window first load, cached, CPU ×1 / ×4 | 74 / 193 ms; FCP 80 / 204 ms; LCP 108 / 256 ms | ≤ 500 ms |
| Page JS heap, six panes after 488 MB drawn | 49 to 68 MB | — |

What the table says and does not say:

- Against 2026-11-25 (`0b7295d1`): the node's base memory is 20 MB where it was 11 MB, and the cold start 71 to 92 ms where it was
  51 ms. Both stay far inside the budgets (50 MB, 200 ms) and nothing was changed for them. The growth was not attributed to a change:
  the two runs are three weeks of features apart. If the memory figure keeps growing at this pace, the next review should find what
  holds it.
- The echo of 34 ms with the other panes quiet is two headless frames (16.7 ms each) of software frame pacing, as in the Linux table
  above (p95 36 against 35.5 ms there); the text itself is on screen in well under a frame (0.07 ms node to node). The Linux miss of the
  echo while five panes flood in one window (p95 358 to 411 ms) is gone here: p95 40 to 44 ms with window credits (ADR-0139).
- **Twelve panes were not measured.** The window's layouts show at most six panes at once (3 × 2); more terminals are tabs, which are not
  drawn, so an echo against twelve flooding terminals needs a different harness than a page with twelve visible panes. Four and six are
  measured. If the budget is to cover twelve, that needs its own step.
- The hub start is of an empty hub. A hub with a large event log pays the replay (see "The log is over the 500 ms budget" above), which
  is not measured here.
- The frame figures are software frames in headless Chrome (`PERF_HEADED=1`, the GPU path, draws a window on the screen and was not
  run: nobody was at the machine).

### Windows 11 again, on 0.3.86 (t-10809, 2026-12-18)

WHITE (Windows 11 Pro build 26300, 32 CPUs), release `agora-bench` built from `v0.3.86`, Git Bash `sh` on `PATH`. The machine was
not idle: Defender (`MsMpEng`) used about one core during the runs.

| Row | Result | Budget | Note |
| --- | --- | --- | --- |
| Keystroke → echo, same machine (p95) | 9.03–9.37 ms (5 runs of `footprint --terminals 10`) | ≤ 16 ms | **met** (17.45–18.21 ms on 2026-11-25). The ConPTY probe alone (`cargo test --release -p agora-platform --lib -- --ignored conpty_echo_latency --nocapture`, `cmd`): p50 0.08, p95 2.71, max 9.47 ms, where conhost's paint throttle held an echo up to ~13 ms on 2026-12-04. The change is not Agora's (the reader is the same); not attributed further |
| Node cold start, warm machine | 111–204 ms, median 140 (12 runs, 10 and 2 terminals) | ≤ 200 ms | met in 11 of 12, above the 65–79 ms of 2026-11-30 |
| Node cold start, first after a boot | not measured | ≤ 200 ms | it needs a reboot of the machine; 2 760 ms on 2026-11-25 |

Where a warm start goes, timed inside `Node::start` (a scratch probe, 7 runs each): with the project 87–126 ms (median 103), without
it 46–68 ms (median 55).
- **Git, about 45 ms:** `discover_checkout`'s three `git.exe` runs go side by side, so they cost one launch. A `git rev-parse` takes
  34–63 ms here (median 38), `cmd /c exit` 12–24 ms.
- **The built-in manifests, 15–30 ms:** 48 kinds. Parsing them takes about 10 ms; `claude-code.toml` (5 ms), `codex.toml` (3 ms),
  `antigravity.toml` and `wrongstack.toml` (1 ms each) are almost all of it. **The other half was a second parse of all of them**
  in `manifests::shadowing`, made only to learn their kinds and needed only when the folder holds a file. It is skipped now when the
  folder holds none: the step went from 15–30 ms (median about 16) to 7–17 ms (median about 9), and the node's own part from a
  median of 55 to 44 ms. Parsing the 48 in parallel threads saved only 2–7 ms (two heavy files in one share) and was not kept.
- **The rest, about 20 ms:** the ledger and event store (3–8 ms), the mesh server (5–7 ms), the update settings (about 7 ms).

The first start after a boot is still over budget in the only cold sample. The 2 760 ms is a single interval.
In both the measured revision (`0b7295d1`) and `7979a7389`, [footprint](../../bench/src/footprint.rs) runs
`git init`, `git add` and `git commit` in the test repository **before** starting the clock. It times
`Node::start` in the benchmark process, connecting to the local service and receiving a successful `ProjectList`
answer. It stops timing before opening any of the 50 terminals. Checkout discovery runs inside the interval,
but those Git calls are not the first launches of Git in this run. Neither the warm split nor the cold total
identifies which step was slow.

On the next authorised cold measurement, keep the same fixture and timer. Record elapsed times in memory at
node entry, before and after manifest loading and checkout discovery, when the control server starts, when
`Node::start` returns, after connecting and after the reply. Print them after the timer stops. Compare the
first run and an immediate repeat of the same build with the same terminal count. Keep the 200 ms budget
on the entire interval.

### Measured on Linux for 0.3.87 (gmktec, 2026-12-19, t-10967)

One real machine: gmktec (AMD Ryzen 7 PRO 6850H, 16 CPUs, 27 GB, Ubuntu 26.04.1, Linux 7.0), the `release-lto` build of the `v0.3.87`
tag (`886991040`, the profile the published binary uses) of `agora`, `agora-fake-agent` and `agora-bench`, and Chrome for Testing 159
headless at 1440 × 900 for the window steps (the tag's own scripts and web build). Not a quiet machine: other agents' sessions kept
the load average between 3 and 7 (11 at the very end), with no cargo or browser run of theirs during the window.

| Metric | Result | Budget |
| --- | --- | --- |
| Binary with the web build | 41,380,600 bytes | ≤ 41,000,000 on Linux then: **over**; inside the 42,000,000 of ADR-0022 Amendment C, accepted 2026-12-19 |
| Node cold start (`agora-bench footprint`, 50 terminals, 3 runs; warm 10 terminals) | 120 to 129 ms (warm 133 ms) | ≤ 200 ms |
| Node base memory | 15.8 to 16.9 MB (warm 15.8) | ≤ 50 MB |
| Memory per idle / busy terminal | 0.18 to 0.19 / 3.92 to 3.93 MB | ≤ 10 MB |
| Idle CPU | 0.00 to 0.20 % | ≤ 1 % |
| Keystroke → echo, node on the same machine (`footprint`) | 0.04 to 0.05 ms | ≤ 16 ms |
| Hub start to its first HTTPS answer (`scripts/perf-hub-start.py`, an empty hub) | new hub dir: median 150 ms (145 to 170, 7 rounds); existing dir: median 95 ms (87 to 110, 14) | ≤ 500 ms |
| Frames with 1, 4 and 6 panes flooding (`perf-panes.mjs`, 4, 8 and 32 MB per pane, 10 runs) | p50 16.7 ms; p95 16.7 to 16.8 (1 pane), 16.8 to 50 ms (4 and 6); 1 to 10 frames of about 100 over 33 ms, 1 to 3 over 50 ms; **main-thread tasks of 70 to 106 ms** with 4 or 6 panes flooding | steady 60 fps, **no task > 50 ms: missed** |
| Key → echo drawn, 4 panes on screen, the other three quiet (`PERF_ECHO_PANES=4`, 4 runs) | p50 15.5 to 16.7 ms, p95 33.2 to 34.5 ms, max 33.7 to 36.6 ms | p95 ≤ 16 ms + headless frame pacing |
| Same, while the other three keep flooding (32 MB per pane, 3 of 3 still flooding at the end, 2 runs) | p50 30 to 50 ms, **p95 67 to 109 ms**, max 71 to 140 ms | **missed** |
| Key → echo drawn, 6 panes, the other five quiet (7 runs) | p50 13.9 to 16.3 ms, p95 32.3 to 33.7 ms, max 32.7 to 36.5 ms | p95 ≤ 16 ms + headless frame pacing |
| Same, while the other five keep flooding (32 MB per pane, 5 of 5 still flooding at the end, 2 runs) | p50 37 to 42 ms, **p95 92 to 97 ms**, max 98 to 118 ms | **missed** |
| Window first load, cold (`scripts/perf-first-load.mjs`, 7 rounds, CPU ×1 / ×4) | first drawn element 376 / 1230 ms; FCP 392 / 1264 ms; LCP 472 / 1264 ms | ≤ 1.5 s |
| Window first load, cached, CPU ×1 / ×4 | 147 / **720** ms; FCP 168 / 764 ms; LCP 224 / 948 ms | ≤ 500 ms (**missed at ×4**) |
| Page JS heap, six panes after 244 to 1952 MB drawn | 41 to 75 MB | — |

What the table says and does not say:

- **Every node and hub budget holds.** The cold start (120 to 133 ms) is above macOS's 71 to 92 ms on 0.3.86 and the 10 ms of the
  Phase 2 exit, still well inside 200 ms; it was not split here. The node's memory (16 MB) is between the Phase 2 figure (4 MB) and
  macOS's 20 MB.
- **The echo against flooding panes misses.** The runs at 4 and 8 MB per pane gave p95 32 to 44 ms "while five flood", but their
  floods had ended before the keys were typed (the script prints "0 of 5 still flooding at the end"): this machine drains 8 MB per
  pane in under two seconds, so those runs time a quiet window. At 32 MB per pane every flood was still running at the end, and the
  echo's p95 is 67 to 109 ms with four panes and 92 to 97 ms with six, two to three headless frames over the budget's 16 ms plus pacing.
  macOS on 0.3.86 measured p95 40 to 44 ms with 5 of 5 still flooding at 8 MB per pane, at 6 to 41 MB/s together against 75 to 90 MB/s
  here, so the two are not the same load. The window credits (ADR-0139) bound each pane's bytes, not the page's main-thread time.
- **Main-thread tasks over 50 ms.** With four or six panes flooding, every run had 2 or 3 tasks of 70 to 106 ms (the budget is none
  over 50 ms); macOS had none on 0.3.86. These are the same tasks that delay the echo above. What they spend was not traced here.
- **The cached first load at CPU ×4 misses** (720 ms against 500 ms; macOS 193 ms). At CPU ×1 it is 147 ms, and cold loads are inside
  1.5 s at both rates. The ×4 rate is a slow laptop's stand-in on top of this CPU, not a measured slow laptop.
  The 720 ms is not reproduced and not explained. A release build of deabf8ebe, not this row's v0.3.87 build, measured the reload after
  a cold load at 440 ms at ×4 on gmktec and the reload after that at 289 ms (t-10969, "Which load is the cached first load" below).
  This row's cold load was also about 1.6 times slower than that build's (1230 against 752 ms), the same ratio as 720 against 440, so
  the code cache written on the first reload does not account for it. Running today's `perf-first-load.mjs` on the v0.3.87
  `release-lto` build would settle the row.
- **Twelve panes were not measured**, as on macOS: the window's layouts show at most six panes; more terminals are tabs, not drawn.
- The hub start is of an empty hub. A hub with a large event log pays the replay (see "Hub cold start against history size" above).
- The frame figures are software frames in headless Chrome (`PERF_HEADED=1` was not run: nobody was at the machine).

### Terminals of one page share their character widths (t-12075, 2026-12-20, mac)

`widthCache.ts` filled each terminal's width cache in one layout (t-10970); six terminals mounted by one layout change still did that six
times. A width depends only on the font family, its size and weights, the letter spacing and the pixel ratio, so the first terminal of
a key now measures and shares the numbers, and the others copy them with no layout. Nothing is shared, or copied, while `document.fonts`
is loading (a width measured in the fallback font is wrong for the real one), a font that finishes loading empties the map, and xterm
emptying a cache (a font, size or pixel-ratio change) measures that terminal anew. Measured in headless Chrome on a MacBook Air, six
terminals mounted in one task with the fonts loaded, median of 7: 216 ms measuring each, 37 ms shared (the first about 36 ms, each of the
other five about 0.04 ms). The first terminals of a page that opens while its fonts load still measure each, as before.

### A font that finishes loading refills the terminals' widths (t-12085, 2026-12-21, gmktec and blackview)

A terminal whose width cache was filled while a web font it names was still loading kept the fallback font's widths until xterm emptied
the cache, so its characters were spaced for the wrong font. `widthCache.ts` now refills every kept cache whose font list names a family
that finished loading, one layout per font for all terminals of it, and draws again only a terminal whose widths changed. Two signals
start it: `loadingdone` (a frame later), and `document.fonts.ready` settling after a fill made while fonts loaded, which refills only
the families still loading at that fill.

The benchmark opens six terminals while their web mono font loads 1.5 s late; the loaded font measures 6.5 px a character, the
fallback 7.813. Per engine, exactly as measured:

- **Chromium** (headless Chrome for Testing 160 on blackview, median of 5): main keeps 7.813 in all six caches; refilled, all six
  hold 6.5 after 254 measures (the filled characters, once), in one task of 4.8 ms. Chromium's `loadingdone` names the face, so that
  path refills. The change's first round, on gmktec (Chrome for Testing 159, median of 7): the same widths, in one task of about 5.6 ms.
- **WebKit** (Playwright 1.64's WebKit, build 2370, on blackview, 5 runs): main keeps 7.813 in all six; refilled, all six hold 6.5
  after the same 254 measures. WebKit fired no `loadingdone` for this font at all, so `document.fonts.ready` refilled; the time of
  that task was not measured (the benchmark times the frames after `loadingdone`).

With the fonts loaded before the terminals open, or when only another (window) font loads late, nothing is measured after the load in
either engine, and Chromium's frames after it take 1.7 to 1.8 ms against main's 1.7 (blackview).

### A character outside the filled set is measured once a page, not once a terminal (t-12085, 2026-12-21, gmktec)

The terminals of a page that share a font took the 254 filled widths from the first one (t-12075), but each still measured every other
character it met alone, with its own `offsetWidth` layout. `widthCache.ts` now keeps, per document and font key, the widths of those
characters too (at most 512 a key; content longer than 16 units is left to xterm): the first terminal of the font that draws one
measures it, the others take its width, and a refill measures them all with the 254 in one layout (a terminal measured again after xterm
emptied its cache measures the characters its key's other terminals shared too, so the key keeps them). A width is kept only once the
fonts have loaded and `document.fonts.check` says every face for that character is loaded, so a late face (a `unicode-range` one
included) cannot leave a fallback width in the map.

Measured on gmktec: six terminals each write 60 characters, 58 different and none of them among the 254 (accented, box-drawing and CJK);
main, the refill-only change and this one interleaved, 9 runs each, medians:

- **Chromium** (headless Chrome for Testing 159): 348 lone measures become 58, and the frames of the write take 19.4 ms in all against
  main's 51.6. The longest frame takes 12.8 ms against main's 12.1, within the runs' spread (main 10.6 to 23.7). One
  `document.fonts.check` costs about 5 µs; without it the longest frame is the same 12.8.
- **WebKit** (Playwright 1.64's WebKit on gmktec): 348 become 58, the frames take 31 ms against main's 99, and the longest is 17 ms
  against main's 18. The last two and a quarter minutes of these runs (of about four) shared the machine with an unrelated run at nice
  10; the four variants ran interleaved within each of the 9 runs, so it fell on all of them alike, and these frame times are medians of
  that window. The Chromium runs ended before it, and the measure counts are exact either way.
- **A font loading late during the write**: nothing is shared while it loads (348 measures, as main), and the refill at its load
  measures the 254 and the 58 in one layout per terminal (312 measures, against the refill-only change's 602). In both engines all six
  terminals then hold the loaded font's width for `é` (the character the benchmark checks), where main keeps the fallback's.

### What the window's main thread does while other panes flood (t-10970, 2026-12-19, gmktec)

The two misses of the Linux row above, traced: a release build of `deabf8ebe`, headless Chrome for Testing 159 on gmktec,
`perf-panes.mjs 32` with `PERF_ECHO_PANES=4`, `PERF_SPLIT` and the new `PERF_CHROME_TRACE` (a Chromium timeline and JS-sampler trace
of the four-pane flood and of the keys typed while three flood). Other projects' test runs shared the machine (load average 5 to 18),
so single figures move by about a third between runs; every comparison below was interleaved.

**The script added work of its own.** It read the panes with `innerText`, which makes the page compute style and layout:
`waitForFunction` polled every flooding pane's text on each animation frame until the floods ended, and the echo step polled the
three flooding panes the same way. In the first trace, half of all style work (352 of 672 ms) ran inside those reads. The script
now reads `textContent`, which needs neither. It also refuses an echo step whose floods ended before its last key (exit status 1):
on this machine 4 and 8 MB per pane ended within two seconds, so the 0.3.87 row's runs at those sizes timed a quiet window under the
flooding step's name. That happened at 32 MB per pane once too, and the run was refused.

**The long tasks are new terminals measuring their characters.** In the four-pane flood, 270 of the 339 ms inside tasks over 50 ms
is xterm's DOM renderer measuring a character's width (`renderRows` → `createRow` → `WidthCache.get` → `_measure`). Each terminal keeps
its own cache and measures each new character (and each bold or italic one) once, with `offsetWidth`: that forces the page's style
to be computed, and in the middle of drawing rows it restyles the 360 to 530 elements of the rows already rebuilt, 5 to 10 ms each.
The flood command's twenty-odd new characters, typed into each pane in turn, gave the four bursts of 60 to 110 ms. Every layout
switch makes new terminals (24 over one run of the script), so each step pays it again. With the flood running steadily and every
character measured, there were no tasks over 50 ms at all.

A temporary change confirmed it: each terminal measured the printable ASCII characters (regular and bold) once right after it
opened, through xterm's private width cache. Interleaved, three runs each:

| Step | Stock: long tasks (longest), max frame | Measured at open |
| --- | --- | --- |
| One pane flooding | 0 to 1 (62 to 78 ms), 33 to 83 ms | none, 17 to 33 ms |
| Four panes flooding | 3 (81 to 116 ms), 117 ms | none, 33 to 67 ms |
| Six panes flooding | 2 (93 to 114 ms), 117 to 133 ms | none, 33 to 50 ms |
| Six panes' rate together | 75 to 91 MB/s | 83 to 100 MB/s |

That change was not the fix: measuring 190 characters one by one took 50 to 800 ms for each terminal as it opened (1 to 4 ms each).

**Built: the widths measured in one layout (`apps/web/src/terminal/widthCache.ts`).** When a terminal draws with the page (the DOM
renderer, the default), a copy of xterm's own measuring element is made for each of 254 entries (the 95 printable ASCII
characters plain and bold, and 64 box, block, arrow and spinner characters agents draw). All of them are laid out together, read
after that single layout and written into xterm's cache where it would have put them. That happens again each time xterm empties
the cache (a change of font, character size or pixel ratio). The cache is a private object of xterm 6.0.0, so `widthCache.test.ts` opens a real xterm and fails
when an update moves or reshapes it; if it is missing, xterm measures as before. Interleaved with stock, three runs each, the same
machine and build:

| | Stock | Measured in one layout |
| --- | --- | --- |
| Long tasks per flood step (1, 4 and 6 panes) | 1 to 3, of 53 to 119 ms | none in all nine steps |
| Longest frame | 67 to 150 ms | 17 to 50 ms |
| Six panes' rate together | 79 to 87 MB/s | 95 to 97 MB/s |
| Cost when a terminal opens | none (each character measured while drawing) | 3 to 9 ms; 15 to 25 ms for the first on a page |
| Echo while three flood, p95 | 55 to 75 ms | 55 to 65 ms |

Characters outside that set are still measured by xterm once each, as before. A batch measure (or one cache shared by a page's
terminals) in xterm itself would cover them too (follow-ups).

**The echo against flooding panes is a separate cost.** Measuring the widths at open did not move it (p95 62 to 101 ms against 68 to
76 stock). Its trace has no task over 50 ms. The page's main thread was busy half to two thirds of the time (46 and 64 % in two traces): style recalculation of the DOM
renderer's rows was the largest item (1.1 s of 6.5 s), then xterm's parsing (0.9 s), then receiving the WebSocket messages (0.8 s),
then painting (about 0.6 s). `PERF_SPLIT` has both legs growing: out → back p50 2 to 6 ms, p95 25 to 60 ms (1 to 4 quiet). The echo waits
behind the other panes' bytes in flight, which are paid for only once xterm has parsed them (ADR-0139). Back → drawn p50 22 to 31 ms,
p95 50 to 93 ms (13 to 25 / 32 to 34 quiet). Holding or gathering the other panes was tried before and did not help (t-3175, t-3204).
That leaves the graphics-card renderer, which has none of the rows' style, layout or paint, and which this script could not measure
then (it read the rows' text).

**Reading the graphics-card renderer (t-10970 (c)).** `perf-panes.mjs` can now read a pane from xterm's own buffer: a page that defines
`window.__agoraTerminals` as a Map before it loads is handed each terminal under its element (renderer.ts; without the Map nothing is
kept), and the echo is timed to the frame after xterm drew it (`onRender`) instead of to the rows' change. `PERF_GPU=1` turns the
graphics-card renderer on and reads that way; `PERF_HOOK=1` reads that way with the page's drawing. The first line names the drawing
each pane really uses and the WebGL driver. On gmktec, headless, one run each under load 8 to 11, the two ways of reading the page's
drawing agree (quiet p50 15.8 and 14.4 ms, p95 33.0 and 33.2; three flooding p95 80 and 88). There the graphics-card renderer drew all
six panes, but with SwiftShader (software), so its figures say nothing about a real card. Those need `PERF_HEADED=1 PERF_GPU=1` on a
machine with a screen, interleaved with `PERF_HEADED=1` alone.

**How much of out → back is the wait for room (t-10990, 2026-12-19, gmktec).** ADR-0139 Amendment A's measurement, a temporary hub
build that times each relayed frame (six panes, five flooding, each key matched to its echo frame, two runs). Out → back p50 47 to 70 ms,
p95 119 to 127. Of it: 8 to 12 / 46 ms until the echo is queued on the hub, 0.5 to 7.5 / 29 to 34 ms queued there (almost all of it
without room), 32 to 41 / 56 to 82 ms after the hub sent it. The wait for room is 16 to 17 % of out → back on average, so the
amendment's change (echoes past the credit) is not built; the numbers are in the ADR.

### Terminal echo and 20 busy panes on a real display (t-9976, t-9977, macOS, 2026-12-19)

The Linux audit (t-9942, headless, software frames) missed two lines: key → echo frame p95 34 to 35 ms with 4 and 12 quiet panes, and
59.2 fps with one noisy pane and 19 active. Rerun on hardware: Apple M4 MacBook Air, Google Chrome in a window on the built-in display
(60 Hz, ANGLE Metal), release hub and node and the web bundle built from one private export of the shared folder (head `c64d335d4`, plus other agents' uncommitted web edits, so the figures are for that tree, not a tag), `perf-panes.mjs` with
`PERF_HEADED=1` and the new `PERF_PANES=<n>` (a grid of n shells written as the window's own layout) and `PERF_FANOUT=1`, three runs
each, the page's drawing (DOM) and the graphics-card renderer (`PERF_GPU=1`, WebGL on the M4, read from xterm's buffer). Other agents'
work shared the machine (load average about 4).

| Panes (all quiet but one) | Drawing | Key → echo frame, p95 per run (ms) | p50 per run (ms) |
| --- | --- | --- | --- |
| 4 | page (DOM) | 35.5, 35.5, 35.5 | 31.5, 31.2, 18.8 |
| 12 | page (DOM) | 35.0, 33.8, 32.7 | 18.1, 18.2, 17.8 |
| 4 | card (GPU) | 35.8, 35.9, 35.4 | 19.1, 34.3, 33.3 |
| 12 | card (GPU) | 35.4, 35.8, 35.5 | 30.8, 27.5, 28.9 |

**The first reading above was wrong by one frame (the script's own).** The table's "key → echo frame" waits for the frame *after* the
text changed, and xterm changes the rows inside an animation-frame callback, whose paint is that same frame: so every echo counted one
frame too many, which is the 18 / 31 ms flip of the p50 and the 33 to 36 ms p95 (two 60 Hz frames) that looked like a window cost.
The script now also splits each key by when the echo's bytes reach the page (`perf-panes.mjs`, 60 keys a run, three runs of each row, DOM and
card):

| Panes | Key → bytes at the page, p95 (ms) | Bytes → the frame that paints the echo, p95 (ms) | Echoes in the first frame after arrival | Key → painting frame, p95 (ms) |
| --- | --- | --- | --- | --- |
| 4, page (DOM) | 2.9 to 3.0 | 17.5 to 17.9 | 60 of 60, every run | 20.3 to 20.8 |
| 12, page (DOM) | 2.2 to 2.8 | 17.9 to 18.0 | 60 of 60, every run | 20.2 |
| 4, card (GPU) | 2.9 to 3.4 | 17.5 to 18.1 | 60 of 60, every run | 20.2 to 20.5 |
| 12, card (GPU) | 3.0 to 3.6 | 18.3 to 18.4 | 59, 59 and 58 of 60 | 20.8 to 21.1 |

**t-9976's arrival reading is met:** the echo is on the screen in the first frame after its bytes arrive (never later, except 1 to 2
keys of 60 in the card renderer at 12 panes, which missed by under 1 ms past the 2 ms allowance). The key reaches the page in about
2 to 3 ms (hub and node included), and the rest is the wait for the next 60 Hz frame (up to 16.7 ms), so the whole key → paint is
p95 20 to 21 ms and p50 5 to 19 ms. A p95 ≤ 16 ms for the whole path is not reachable on a 60 Hz display without predictive echo (the
budget table's own "with predictive echo" line): the wait for the frame alone is 16.7 ms. The graphics-card renderer is not faster than
the page's drawing here. The budget's wording is unchanged (the leader's call).

| 1 noisy pane and 19 ticking (one line a second) | Drawing | Frames a second | p95 / max frame (ms) | Frames over 25 ms | Long tasks |
| --- | --- | --- | --- | --- | --- |
| 10.1 s window, 1 GB offered | page (DOM), 3 runs | 59.9, 59.9, 59.9 | 18.3 to 18.6 / 18.6 to 18.7 | 0 of 604 | 0 |
| 10.1 s window, 1 GB offered | card (GPU), 3 runs | 59.9, 59.9, 59.9 | 18.3 to 18.4 / 18.7 to 18.8 | 0 of 604 | 0 |
| 100 MB, printed at 57 MB/s (1.7 s) | page / card, 3 runs each | 59.4 to 59.7 | 17.8 to 18.5 / 18.5 to 18.7 | 0 | 0 |

**t-9977 is met on hardware:** 60 fps (59.9) with 20 panes, one of them printing far above 10 MB/s (57 MB/s when the page has 100 MB to
draw; the 1 GB run printed for the whole 10 s window), no frame over 25 ms and no long task, in both drawings. The Linux audit's
59.2 fps and eight slow frames were software frames. Not measured here: a second window, a remote node (the loopback hub only), a
display above 60 Hz.

### Which load is the cached first load (t-10969, 2026-12-19)

ADR-0022's "≤ 500 ms cached" does not say which load it means. Until t-10969, `perf-first-load.mjs` timed the reload right after a cold
load. That one reload is a different load from every later one: on it, Chrome's V8 writes its code cache for the window's scripts, on
the main thread, after they ran and before the first paint (`v8.produceModuleCache` in a trace). It does so once per browser profile and
build. The loads after it read that cache. Release builds of deabf8ebe, headless Chromium, CPU ×4, window drawn, p50 of 7:

| Machine | Cold | First reload | Second reload | Third reload |
| --- | --- | --- | --- | --- |
| blackview | 797 ms | 433 ms | 295 ms | 277 ms |
| gmktec | 752 ms | 440 ms | 289 ms | 260 ms |

At CPU ×1 the same steps are 279 / 114 / 77 / 73 ms (blackview) and 282 / 122 / 78 / 74 ms (gmktec). In a trace of the first reload at
×4 the code cache costs about 150 ms: index 26 ms, `windowMain` 44, `teamActions` (the generated protocol) 50, and the rest smaller.

The script now reports the three loads apart: cold, the first reload, and the cached load (the second reload, what a person sees on
every start after the first). The 500 ms budget is held to the cached load (the project leader's call, 2026-12-19). The first reload is
reported so a growth in the code the window runs before its first paint still shows, since that cost grows with it.

Where the cached load at ×4 goes (a trace of the second reload with the CPU profiler, blackview, ~360 ms traced): React's first render
about 90 ms; the browser's own work (style, layout, module set-up) about 110 ms; reading and checking all 24 starter themes about 46 ms
(the palette's "Theme" rows and the closed theme chooser each asked for every theme); the English Fluent file's parse about 32 ms; the
protocol module's own set-up about 17 ms. 33eb0e1ac reads a starter theme only when it is chosen or the chooser opens: at ×4, the first
reload went from 440 and 442 ms to 388 and 406 ms and the cached load from 277 and 290 ms to 253 and 244 ms (two alternating pairs of
7 rounds on blackview). The script as it is now, on deabf8ebe with that change (blackview, window drawn p50 of 7): CPU ×1 cold 291,
first reload 104, cached 67 ms; CPU ×4 cold 774, first reload 431, cached 248 ms, inside the budget.

t-10982 parses an English or Turkish message when it is first shown, not the whole file at start: the source is indexed once with the
regex Fluent's own reader splits it by, and each entry is parsed alone (a test holds every message in both languages to what the whole
file gives). At ×4 the cached load went from 258 and 265 ms to 247 and 243 ms (two alternating pairs of 7 on blackview). What is left
of it is the index pass over English's 5,304 entries, about 13 ms at ×4; parsing the messages a start shows is about 5 ms.

### The window's start path: two splits (t-10969, 2026-12-19)

**The window's start path: two splits priced, neither taken** (t-10969, 2026-12-19; the leader: record, not now). The cached first load
at CPU ×4 is 243 to 248 ms against 500 ([numbers](#which-load-is-the-cached-first-load-t-10969-2026-12-19)),
and the first reload after a release, on which V8 writes its code cache (~40 ms per MB of start-path script at ×4: index 26 ms,
`windowMain` 44, `teamActions` 50), is about 400 to 430 ms. Two splits would make both smaller:
- **P1, the protocol after the first paint.** `teamActions` (1,116 KiB) is 1,055 KiB of generated protocol (`src/gen/agora.js`,
  already without verify or convert, `encode` pruned to what is sent). Loading it behind the shell's first paint, through one loader
  for the 11 files that import it, would save about 50 ms of the first reload and 20 to 30 ms of every cached load (its own set-up is
  17 to 20 ms). The connection then starts after the paint, so live data comes no sooner. About 2 to 3 days; estimated, not measured.
- **P2, the screens a start never draws, behind `React.lazy`.** About 300 KiB of `windowMain` (1,077 KiB): Phone 31 KiB, CardThemes
  29, FleetConsole 19, ThemeEditor 18, NetworkView 18, SharedSettings 16, FileManager 16, FleetMap 14, PluginsDialog 13,
  CatalogGallery 13, PackDialogs 12, the settings pages and the install and update dialogs. Estimated at about 12 ms of the first
  reload and 5 to 10 ms of a cached load; about a day, with a visual check of each one's loading moment. Polish, one screen at a time.

### The protocol's messages as a table (t-16954, 2026-12-29)

protobufjs writes a reader and a writer out for each message, field by field. In the window's build `codecTable.ts` makes one row of names,
numbers and types from each class, and `src/net/messageTable.ts` makes the class from its row when the page loads. The protocol's code
went from 82,616 to 44,565 bytes as embedded, and the whole window from 1,918,024 to 1,879,990 (AERO, one source, both forms). The generated file, the schema and every caller stay as they are, and tests and `npm run
dev` run the generated file itself.

- **What stays written out** is in one list, `WRITTEN_OUT` in `codecTable.ts`: every event, the frequent ones' content, conversations, an
  agent's activity, and the long lists of the first snapshot. By the table these took 1.1 to 1.8 times as long. A new message goes to the
  table by itself; add it to the list when it comes many times a minute or by the hundred. Terminal output is no protobuf message.
- **It cannot differ silently.** The build writes each class again from its row and stops when that is not the generated code, so also at a
  field of a new kind or a new protobufjs. `codecTable.test.ts` compares every message of the schema, whole, cut off, damaged and sent twice.
- **To rule it out** when a fault is looked for: `AGORA_WRITTEN_CODECS=1 npm run build` leaves everything written out.

Chrome 159 on AERO, alone, `scripts/perf-codecs.mjs`, made-up content; the median of 14 fresh pages for the first two, of 16 rounds for the
rest:

| | Written out | With the table |
|---|---|---|
| Loading the protocol's code in a fresh page | 50.4 ms | 25.5 ms |
| The first snapshot after it, 428 kB | 22.2 ms | 18.5 ms |
| The same snapshot once warm | 3.54 ms | 3.61 ms |
| A frequent event | 4.27 µs | 4.27 µs |
| A chat of 500 entries | 753 µs | 778 µs |
| An answer to a command (by the table) | 3.03 µs | 3.02 µs |
| A command sent (by the table) | 9.06 µs | 10.16 µs |

The chat runs the same code on both sides and still moved between ×0.91 and ×1.08, so a smaller difference than that is not seen here.

### Web timing through the browser harness (2026-12-23)

**Web timing through the browser harness is not the product's** (2026-12-23). `scripts/browser-harness.mjs` gives the hub `--web DIR`,
served raw: a first load at 200 ms and 1 Mbit took 35 s there and 9.3 s through the embedded window (1,075,584 bytes over the wire,
everything gzip, assets kept for a year). Its hub's certificate is self-signed, and Chromium keeps no HTTP cache for an origin with a
certificate error, so a second load cannot be measured there either. A timing script that needs the product's numbers starts the
hub without `--web`, on a binary whose window is embedded, and a second load needs a certificate the browser trusts.

### An hour in one window: nothing gathers (2026-12-24, macOS)

One window, four agents that stay (three chats, one shell), scratch hub and node, headless Chrome and WebKit. Each round visits two
chats, the shell, the 3D Office and the Map, and ends in the first chat: 240 rounds with nothing new arriving, then 240 with a prompt and
300 lines of terminal output each. Counted every 20 rounds after a forced collection. This adds the Map and a fixed set of agents to the
[four sessions of 22 December](../reviews/2026-12-22-window-long-session.md).

- Quiet, round 20 to 240, both engines: elements, `window` and `document` listeners, timers and observers stay the same. Each round makes
  one WebGL context and none stays live (since t-19515 it goes once its drawing is done, so leaving the Office never waits for it). Chrome's DOM nodes and listeners stay at 880 and 343. Its heap goes from 23.1 to 26.2 MB, which
  is 6 kB a round after round 80.
- Work: elements grow with the chat, by about 12 a round, and stop at 2 818 from round 180 on, where the chat shows no more. Chrome's heap goes from
  26.3 to 27.7 MB and is flat from round 80 on (27.2 to 28.4 MB).
- What grows in the quiet rounds is the code Chrome compiles. Between two heap snapshots 120 visits apart the heap grew by 1.3 MB, and
  machine code and bytecode alone by 1.6 MB; the window's own objects grew by about 10 kB.
- Not measured: WebKit's heap; a window that stays open for days; more than four agents.

### Binary size with web assets

[ADR-0022 Amendment B](../adr/0022-performance-budgets.md#amendment-b-linux-release-size-and-cli-optimization)
set a Linux limit of 41,000,000 bytes before packaging; [Amendment C](../adr/0022-performance-budgets.md#amendment-c-the-entry-packages-level-reaches-the-whole-program-linux-0387-is-over-again)
raised it to 42,000,000 on 2026-12-19 (option B: the entry package stays at `s`). The tables below compare with the limit of their day. The published `release-lto` build optimizes only the
`agora` entry package for size (`opt-level = "s"`). The TUI and all other packages stay at level 3.
Under fat LTO that is not what happens: the link-time pass over the whole program runs at the entry package's level, so every
crate's code is in effect at `s` ([ADR-0022 Amendment C](../adr/0022-performance-budgets.md#amendment-c-the-entry-packages-level-reaches-the-whole-program-linux-0387-is-over-again),
t-10866, accepted with option B). The board draw measured through such a link is 1.6 % slower than with no override, inside the 3 % tolerance.
With package overrides, Cargo 1.99.1, pinned in `rust-toolchain.toml`, needs explicit `strip = true` to
preserve symbol stripping. Local `--release` builds and ordinary benchmarks keep their previous settings.

On Linux x86_64 at `f1cf7f43f`, the executable shrank from 43,463,544 to 40,661,368 bytes with the same
embedded web client. Both builds used `cargo build --locked --profile release-lto --target x86_64-unknown-linux-gnu -p agora`.
The compiler log showed `strip=symbols` and `file` confirmed a stripped ELF. The 338,632 bytes left
could disappear in a dependency update. Recheck the linked executable before each release. If it grows past
the limit, measure level `z` on the entry package again before considering a change to the TUI.
The [earlier comparison](../reviews/2026-12-17-linux-release-size.md) measured a 6.62% increase in median
board draw time when the TUI also used level `s` (t-9975, t-10361).

[Release 0.3.84](https://github.com/ersinkoc/Agora/releases/tag/v0.3.84) (`35b65870f`) includes the entry-package
override from `833d5cd33`. The release workflow copies the linked Linux executable directly to each download.
The published file lengths leave the following room under Amendment B.

| Linux target | Published bytes | Bytes below 41,000,000 |
| --- | ---: | ---: |
| `x86_64-unknown-linux-gnu` | 40,719,608 | 280,392 |
| `aarch64-unknown-linux-gnu` | 34,756,080 | 6,243,920 |

[Release 0.3.86](https://github.com/ersinkoc/Agora/releases/tag/v0.3.86) (`dfd9abc1a`, t-10509) exceeded
the Linux budget on x86_64. Both downloaded executables matched their SHA-256 files and passed signature
verification with the repository's release key. The x86_64 executable passed all 17 [smoke checks](../fordevs/rc-smoke.md)
with the runner from `6cdf75314` and the fake agent built from the tag. ARM64 was measured without running it.

| Linux target | Published bytes | Relative to 41,000,000 bytes |
| --- | ---: | ---: |
| `x86_64-unknown-linux-gnu` | 41,113,976 | 113,976 over |
| `aarch64-unknown-linux-gnu` | 35,149,296 | 5,850,704 below |

The signed x86_64 downloads grew from 40,746,360 bytes in 0.3.85 to 41,113,976 in 0.3.86 (+367,616).
Five file-backed ELF sections account for most of the growth (`readelf -SW`, excluding `NOBITS`).

| Section | 0.3.85 bytes | 0.3.86 bytes | Increase |
| --- | ---: | ---: | ---: |
| `.text` | 31,399,728 | 31,702,000 | 302,272 |
| `.rodata` | 4,661,952 | 4,694,720 | 32,768 |
| `.eh_frame` | 2,396,504 | 2,417,552 | 21,048 |
| `.gcc_except_table` | 1,163,468 | 1,172,856 | 9,388 |
| `.rela.dyn` | 475,272 | 477,408 | 2,136 |

Two more sections grew (`.eh_frame_hdr` by 1,928 and `.data.rel.ro` by 1,504).
Bytes outside the sections, including alignment gaps, fell by 3,428.

The downloads lack symbol names. To estimate crate contributions, both tags were built locally
with the same 0.3.86 web assets, Rust 1.99.1 and the release target. The two overrides keep symbols
in the executable, including those from the entry crate.

```sh
cargo build --locked --profile release-lto -p agora --target x86_64-unknown-linux-gnu \
  --config 'profile.release-lto.strip="none"' --config 'profile.release-lto.package.agora.strip="none"'
nm -S --defined-only --demangle=rust target/x86_64-unknown-linux-gnu/release-lto/agora
```

Local `.text` grew by 302,208 bytes, 64 fewer than the published increase. The table sums `t` and `T`
symbol sizes once per address, grouping by the leading crate path after any opening `<` characters.
These are the five largest increases. Generic code counts under its symbol's crate, even when a
different crate uses it. Inlining and alignment also limit attribution.

| Crate | 0.3.85 bytes | 0.3.86 bytes | Increase |
| --- | ---: | ---: | ---: |
| `agora_node` | 5,423,420 | 5,503,712 | 80,292 |
| `core` | 4,329,596 | 4,381,881 | 52,285 |
| `agora` | 1,788,814 | 1,826,194 | 37,380 |
| `agora_hub` | 3,725,197 | 3,755,992 | 30,795 |
| `prost` | 2,470,379 | 2,500,997 | 30,618 |

The next two workspace increases were `agora_protocol` (+18,464) and `agora_adapters` (+18,342).
Within `core`, slice sort symbols naming `local_board::Row` grew from 20,397 to 51,262 bytes.
One stable sort specialization used by `LocalBoards::handover_rows` accounts for 22,898 bytes
in 0.3.86. These bytes are already included in the table.

[Release 0.3.87](https://github.com/ersinkoc/Agora/releases/tag/v0.3.87) (`886991040`, t-10866) is further over. Both Linux
executables, the AppImage and the .deb match their SHA-256 files and verify against the release key; the x86_64 executable passed
all 17 smoke checks.

| Linux target | Published bytes | Relative to 41,000,000 bytes |
| --- | ---: | ---: |
| `x86_64-unknown-linux-gnu` | 41,380,600 | 380,600 over |
| `aarch64-unknown-linux-gnu` | 35,345,904 | 5,654,096 below |

The x86_64 download grew 266,624 bytes from 0.3.86, mostly `.text` (+214,784), then `.rodata` (+28,672), `.eh_frame` (+12,872)
and `.gcc_except_table` (+7,532). Unstripped local builds of 0.3.85 and `4acbb1760` (as above) put the code growth since 0.3.85 at
535,228 bytes: `agora_node` +174,956, `core` +88,875, `prost` +41,866, `agora` +40,901, `agora_hub` +38,432, `agora_adapters`
+33,868, `agora_protocol` +28,326. By module it is spread over about a dozen of 10–35 KB each. The options, `z` on the entry package
measured against `s`, are in ADR-0022 Amendment C.

Release profile comparison (t-6240) used v0.3.68 (`75307e476`), Rust 1.99.1, and the same embedded web build within each pair.
Sizes are raw binary bytes before any release signing or packaging.

| Target | Thin LTO (`release`) | Fat LTO (`release-lto`) |
| --- | ---: | ---: |
| Windows x86_64 (WHITE) | 48,386,048 | 46,294,528 |
| Linux x86_64 (Debian Bookworm container on WHITE) | 42,012,792 | 39,553,272 |
| macOS arm64 (native) | 35,737,184 | 33,253,264 |

Windows and Linux embedded the same Node 22 web build. The macOS pair used a Node 24 web build, and its Cargo outputs include the
linker's ad hoc signature.

Historical measurements (t-4447, t-4458, 2026-12-08) used the release profile's thin LTO, one codegen unit and strip. 0.3.61 as
installed: Linux x86_64 42.6 MB, macOS arm64 36.8 MB, Windows x86_64 48.1 MB, against the 40 MB budget. On Linux (`7d1b1984b`) the
parts were: 37.1 MB without the web app, which was embedded raw (5.5 MB); a fat LTO build 40.3 MB; `opt-level = "s"` 34.0 MB (not
taken: it trades the hot paths' speed). Code by crate (unstripped, `nm`): agora-node 4.3 MB, the standard library's core and alloc
6.2, agora-hub 3.5, prost 2.3, agora 1.7, agora-protocol 1.4, agora-tui 1.2, C and unnamed symbols 6.2; no single cheap cut.
Since t-4458 the web app is stored raw deflate where that is smaller (1.4 MB for 5.5) and each file is inflated once, on its
first request, so the hub serves the same bytes (checked file by file against `apps/web/dist` from a hub without `--web`); since
t-6524 a browser that accepts gzip gets the stored stream in a gzip frame instead, with nothing compressed at request time. Release
builds pack with zopfli since t-15599 (the same format, searched for longer; other builds keep flate2, which is quick): 1,814,345 bytes
instead of 1,888,176 for the same files, so the binary and every first load are about 4 % smaller. It costs about 40 s of processor
time per release build, 10 s with four jobs. `scripts/check-web-size.mjs` still measures by level 9, so the budget below has no new
room from it. The
estimated sizes after t-4458 were 38.5 MB on Linux, 32.7 MB on macOS, and 44 MB on Windows.
In the earlier 48.13 MB Windows x64 build, WHITE measured 4.6 MB in `.xdata` and 1.2 MB in `.pdata`. These PE tables carry the
unwind metadata that ELF stores more compactly in `.eh_frame`.

### Code cuts for the Linux binary (t-10866, t-10993, 2026-12-19)

**Code cuts for the Linux binary (ADR-0022 Amendment C, option D)** (t-10866, t-10993, 2026-12-19). The maintainer took option B:
the Linux limit is 42,000,000 bytes. The published 0.3.87 executable (41,380,600) is 619,400 under it; main at 474c794e4 is about
41,544,000 (about 456,000 under, some 1.5 releases of the recent growth). t-10993 measured the cuts on that tree (`release-lto`
unstripped, then `strip`; each figure is the stripped file's change, and the figures do not add up):
- `Manifest`'s derived TOML reader: with no reader at all the binary is 721,280 smaller; of the removed code 547,399 bytes are the
  reader (`visit_map` alone 226,132), 49,240 toml code only it uses, and 62,725 `validate` and other manifest code a replacement still
  needs. So at most about 650,000, less what a hand-written reader over toml's `Table` costs (not measured). Each type is read once:
  nothing is duplicated.
- `prost`: 3,043,184 bytes, of which 1,601,828 are copies under one name at different addresses, but most are not byte-identical.
  Sharing generics across crates (`-Zshare-generics`, nightly only, measured not proposed) saves 651,776 for the whole program; no
  stable code lever for `prost` alone was measured (non-generic per-message wrappers would be a large refactor).
- The largest closure of `Node::start_inner` (`{closure#76}`, the `agora-supervise` loop, 131,129 bytes) is needed code inlined once:
  moving it out moves the bytes. Estimated, not built.
- The stable sort in `LocalBoards::handover_rows` (22,898 bytes; preserve the order of tied rows) is not measured.

### The web bundle's size (t-6516, 2026-12-12)

`scripts/check-web-size.mjs` runs at the end of `npm run build` in `apps/web` (so in the web gate, local-ci, CI and release builds)
and fails when a size is over its budget. A change that must pass a budget raises it in the script and here, with the reason, in the
same commit.

| Size | Budget | 7d1b1984b (2026-12-08) | v0.3.68 | ac3c62e3a (2026-12-12) |
| --- | ---: | ---: | ---: | ---: |
| Entry chunk (`index-*.js`), gzip: every page loads and parses it before its first paint; since t-6575 the sign-in screen alone | 207,000 (1,100,000 until t-6517, 935,000 until t-6575) | 868,735 | 1,036,271 | 1,058,413 |
| The window (`windowMain-*.js` and the chunks it imports, t-6575), gzip: loaded at once with a session, else behind the sign-in screen | 776,000 (761,000 until 2026-12-19, 732,000 until the t-6760 follow-up) | in the entry | in the entry | in the entry |
| A window opened with a session: the entry and the window, gzip | 987,000 (972,000 until 2026-12-19, 935,000 until the t-6760 follow-up, t-6575 before) | 868,735 | 1,036,271 | 1,058,413 |
| Office and its renderer (`Office-*.js`, `OfficeRenderer-*.js` and their static imports outside the window, counted once), gzip. Only 3D asks for the renderer | 221,000 (213,000 until the t-6760 follow-up) | 192,644 | 196,320 | 203,704 |
| The whole `dist` as the binary embeds it (`crates/agora/build.rs`: raw deflate at level 9 where smaller) | 1,920,000 (1,890,000 until the new look, 2026-12-28; 1,860,000 until 2026-12-25's ADR-0210 raise; 1,800,000 until 2026-12-20's Nightfall raise, t-12096; 1,760,000 until 2026-12-19's Amendment C build; 1,620,000 until the shipped font, t-10263; 1,580,000 until the t-6760 follow-up, 1,660,000 until t-6517) | 1,377,090 | 1,556,635 | 1,586,500 |

**Where to look first (2026-12-24, t-15178).** On tree `0279fdd0f4d6` the window's 37 chunks take 766,353 of
776,000 gzip bytes. The embedded build has 14,268 bytes left. Check what must load at startup before adding to either.
Loading a feature on demand can save startup work. Its files still count toward the embedded limit.

**The window comes in two pieces of its own (t-15604, 2026-12-27).** The bundler by itself puts each group of modules that two chunks
share in a chunk of its own, and small chunks compress worse: the window came in 40 pieces. A place taken out of it to load on its own
added more of them; the first one tried made the window larger, 784,496 bytes in 65 pieces. `windowInTwo` in `apps/web/vite.config.ts`
keeps everything `windowMain.tsx` imports directly or through its imports, without what the entry has already, in two chunks: the
protocol's code, and the rest. The window went from 773,249 to 752,151 gzip bytes and the embedded build from 1,888,358 to 1,864,369.
After an update that changes one line a browser fetches about 845,000 bytes again, not 932,000. **Not in one piece:** that is as small,
but `perf-first-load` drew the window later on a first visit at CPU x4 in 5 of 5 rounds taken in turn (886 to 962 ms, before 731 to 860):
a browser prepares the files of a page side by side. In two it is as quick as before (six rounds in turn on gmktec, beside other work,
median of the rounds' p50: cold x4 798 ms, before 811; cached x4 258 ms, before 292).

**The phone's screens load on their own (t-15604, 2026-12-27).** A computer loaded them and never showed them. They are a part now
(`apps/web/src/phone/DeferredPhone.tsx`, on `components/deferredPart.tsx`): the window went from 752,151 to 743,428 gzip bytes, the
embedded build from 1,864,369 to 1,869,147, as a chunk compresses worse alone. A window as narrow as a phone asks for the part beside the
window's own code (`main.tsx`) and waits for both before its first drawing, so its frame never stands there empty; any other fetches it
once it is drawn and idle, so made narrow later it is there, also while the hub is away. `scripts/e2e-phone-part.mjs` checks this, and a
part whose file an update took away. The next place to take out goes the same way, cut where the place is opened.

**So do a project's own pages (t-15604, 2026-12-27):** its tasks, Flow, Team, Workspaces, GitHub and settings, and the project's dialog
(`apps/web/src/shell/DeferredBoard.tsx`). The window went from 751,404 to 696,868 gzip bytes; the embedded build is
1,857,278. What is won is room, not time: measured on gmktec with a delay added to each request and no limit on
bandwidth, the first load is not quicker. A window opened at a project asks for them beside its own code, as a phone does for its screens
(`scripts/e2e-board-part.mjs`). The dialog's frame, with the project's name and its close, stays in the window (`shell/ProjectDialogFrame.tsx`): it
answers a press made before the part is in, and holds the words when an update took the part's file away. What the window hands to them (`components/boardContexts.ts`, `components/teamSource.ts`) stands apart, so
that offering it loads none of them. Two things to know for the next one. What holds a module in the window is any static import on the way
from `windowMain.tsx`; the gallery's `galleryParts.ts` was one, so the gallery takes the board from the board's part. And a new dynamic
import must name a file with code of its own: one that only passes on modules the window has made the bundler take the words and the JSX
runtime out of the entry, and the window's count rose to 794,605.

**Fewer files count most on a far line.** The hub speaks HTTP/1.1, so a browser asks for six files at a time, and forty small ones wait in
seven rows. A first visit on a phone (390 px, loads of the builds taken in turn on gmktec, median): with 500 ms added to each request
4,785 ms before, 2,740 in two pieces with the phone's part asked for afterwards, 2,247 asked for beside them; with 100 ms and CPU x4
1,506, 1,071 and 1,004; with nothing added and CPU x4 723, 643 and 659. Reloads were the same or quicker.

**What the build leaves out of the generated protocol code (2026-12-25).** `apps/web/pruneEncode.ts` drops, besides the encoders and
decoders nobody calls, the unused `create` functions, the blocks that keep unknown fields (protobufjs drops those fields by default)
and the types whose name the app never writes. On the tree with the pause dialog that took the window from 775,801 to 772,015 gzip bytes and
the embedded build from 1,862,699 to 1,858,895. The build stops when the generated code or the app no longer fits these rules.

**Shorter encoders (t-16249, 2026-12-28).** A generated encoder asks of each field whether the message has it itself, although the test
beside it already leaves out the class's default. `slimEncode` in the same file takes that question out and writes the 64-bit test and
the 64-bit zero once: the window goes from 710,199 to 701,886 gzip bytes and the embedded build from 1,867,254 to 1,858,996. The build
holds each field's test against its default and counts the fields; one that does not pair stops it. `pruneEncode.test.ts` compares the
bytes of every message type with the encoders as generated: each field at its zero and its ends, whole messages from a fixed seed, and the published fixtures.
Encoding got a little quicker (Node: a terminal input in its command 0.29 to 0.25 µs, a 527 kB snapshot 0.70 to 0.60 ms).

**Less in the built files (t-17982, 2026-12-30).** Build-only steps in `apps/web/vite.config.ts`; each stops the build when the library
it reads has changed, and its test compares before and after. Bytes are of the embedded build, on the tree of round 67 (1,904,368).

- `highlightWords.ts`: CSS and SCSS share one copy of highlight.js's word lists: 3,742.
- `shaderText.ts`: three's shader texts without indents and the spaces that part nothing: 1,630. ANGLE hands the driver the same text for
  all 268 shaders of 14 materials, three kinds of shadow, with and without instances, fog and clipping.
- `shaderSwitches.ts`: three's shader text for materials and features the Office does not use: 10,553 (1,906,701 to 1,896,148, on the tree
  of round 68). The driver gets the same text for the three materials it does use. `src/office/shaderSwitches.test.ts` reads every file that
  uses three and names a new material, addon or setting that needs a text the build no longer has.

**React's functions by their own names (t-19457, 2027-01-02).** React ships as CommonJS, so the bundler wrote each use as a member of one
object, `(0, Q.jsx)(…)`: 16,238 times in the whole build, 12,408 of them `jsx` and `jsxs`. In the build `reactNames.ts` puts a small module in
front of `react` and of `react/jsx-runtime` that hands the same functions on by name. The names are read from React's production files; one
they do not export stops the build. On the tree of round 90 the window goes from 728,708 to 722,727 gzip bytes and the embedded build from
1,916,244 to 1,906,590. The dev server and the tests have React as it is.

**A project's pages in one file, the samples in another (t-19457, 2027-01-02).** A project's pages are asked for together but came in
several files, and small files compress worse. `windowInTwo` also puts what only these pages have in `boardProject`, and what only the
component samples of the browser scripts have in `galleryScreens`. On the tree of round 98 the build goes from 62 script files to 55 and
the embedded build from 1,908,392 to 1,902,947. The window stays as it is (724,153 and 724,117 gzip bytes); a project's pages go from
69,351 to 65,924 beside it. Opening one sample fetches all of them, 123,420 bytes; no page a person uses leads there.

Two proposed cuts (t-7222) would change what we check. Removing Gallery and Catalog from release builds would make
the visual checks of `#/gallery` run on a different build. In `net/view.ts`, `holdEarly` bounds the encoded events it
keeps. Using the incoming frame length instead would measure different bytes.

**First tap after returning on a phone (2026-12-24).** On a signed-in 390 × 844 Chromium page with 4× CPU slowdown,
300 ms latency and 1.6 Mbit/s, the first agent row took a median 7,316 ms to accept a tap cold and 911 ms warm
(seven runs of the embedded build). Hinting 30 modules after the theme script in the test browser brought the cold
median to 6,866 ms (five runs) but delayed the entry from 2,063 to 4,407 ms. Leave those hints out unless frequent
cold starts justify another trial. Check sign-in in safe mode and with storage unavailable too.

**After the frame and Nightfall cleanup (t-12428).** The build on d206f6d7a measured 1,788,361 embedded bytes. Removing five
unused groups of CSS brought it to 1,788,018 bytes. Adding 5 % to that measurement gives 1,877,419 bytes. The existing limit of
1,860,000 leaves about 4 % headroom, so it stays in place.

**The font without the weights nobody sees (t-15599, 2026-12-26).** The two Inter files held the weights 100 to 900, and the window
draws 400 to 900. Cut to those, with every character kept, they went from 123,088 to 90,796 bytes. In Chromium at twice the pixel
density, eight weights at five sizes in both themes came out the same pixel for pixel. The limit stays at 1,890,000.

**Raised for the new look (2026-12-28).** Round 47 stood at 1,866,866 bytes as embedded. The look's parts are styles and words in two
languages: with all of them it measures 1,889,621.
A search for what the look leaves unused found under 1 KB: the styles without a user are the code colours' and the terminal's own
names, and 13 texts of about 1.9 KB before packing. The component gallery and the demo's data (36 KB) stay in the program: the browser
scripts open them on the files we ship, and without them the tests would run on another build than people get. The maintainer approved
1,920,000 ("boyut evet", 2026-12-28, relayed by the project leader). It is a line to keep, not room to fill. The gzip budgets stay.

**Raised for the pause of all agents and what waits beside it (ADR-0210, 2026-12-25).** With the pause's window part the whole app as
embedded came to 1,862,367, 2,367 over 1,860,000; the part itself takes about 7,200: its dialog 2,186, its texts in two languages 1,788,
its demo 340 and the rest its card, its signing and its view. Nothing in it could go without a control or a text. The maintainer approved
1,890,000 ("ikisi de evet", 2026-12-25, relayed by the project leader). The gzip budgets stay: the window stands at 774,319 of 776,000,
so the next part needs a look at what must load at startup.

**Raised for a while again, for Nightfall (t-12096, 2026-12-20).** The whole app as embedded stood at 1,778,100 of 1,800,000 (98.8 %)
on c8cc393a9, with Nightfall's screens still to land. A measured search found no cut of the size needed that changes nothing: no
module ships twice, the CSS and the generated codecs hold little that is unused, the locales carry no comments, and the fonts are
subset already; the generated codec's repetition that remains saves under 1.5 kB once deflated. The maintainer approved a temporary
raise by 60,000 to 1,860,000 ("önerilerine evet", 2026-12-20, relayed by the project leader). The plan was to revisit the limit after S5 and S6.

**Raised for a while for the six places (2026-12-19).** The whole app as embedded stood at 1,762,080, over 1,760,000, with the list and
detail kit (ADR-0024 Amendment C, S2), and each later step of that build adds a few kB before S5 and S6 take code away. The maintainer
approved a temporary raise by 40,000 to 1,800,000 for that build ("evet", 2026-12-19, relayed by the project leader). The review above covers both raises.

**Raised for room to build (2026-12-19).** The window stood at 760,245 of 761,000 (99.9 %) on f830c5e14, so every new feature fought
for the last few hundred bytes. Moving the demo data out of it (9d5dce5f3) took it to 754,492 (99.1 %); the maintainer then approved
raising the window by 15,000 to 776,000 and the session by the same to 987,000 ("web bütçesine onayımı aldın say, evet onaylıyorum",
2026-12-19), which leaves about 2.8 % room. The entry, the Office and the whole app as embedded (1,748,335 of 1,760,000) stay.

**Raised for the shipped font (t-10263, 2026-12-17).** The window ships its UI font (ADR-0024 Amendment B): Inter in two woff2 subsets,
47,660 and 76,712 bytes, already compressed, so the whole `dist` as embedded went from 1,580,698 to 1,706,874 bytes at 5817ea9e3 (the
rest of the step adds about 1.8 kB). Its budget rose by the 140,000 bytes the project leader agreed, to 1,760,000 (97.0 %). The fonts
are not part of any chunk: the entry, the window and the session stay within 0.2 % of what they were (179,004, 733,708 and 912,712
gzip). A page loads only the subset its text needs (Latin for English; Latin Extended too for Turkish), with `font-display: swap`, so
no text waits for them.

**Room from the font (t-16249, 2026-12-28).** The Latin Extended file leaves out the letters only phonetic writing uses (most of
U+0250-02B8, all of U+1D00-1DBF): 42,680 bytes in place of 55,188. The ones a living language writes stay (Azerbaijani's schwa, the
hooked and open letters of West Africa; `fonts.test.ts`), and the system's font draws a phonetic one. The 82
Vietnamese letters of U+1EA0-1EF1, never in the file before, came in the same day: 44,584 bytes.

**Raised after t-6760 (2026-12-15).** Four budgets moved because the build stood at 98 to 99 % of them (window 98.8 %, session 97.8 %, Office 95.7 %, whole `dist` 99.3 % at e55a418f5): the window to 761,000, the session to 972,000, the Office to 221,000 and the whole `dist` as embedded to 1,620,000, each about 5 to 6 % over what it measured; the entry's stays at 207,000 (92.4 %). The maintainer's bundle diet (t-7222) goes on; a budget is lowered again when it frees room.

Bytes, decimal. Each build is a clean export with the same `node_modules`. The budgets were set about 4% (entry) and 5% over the last
column; t-6517 lowered the entry's below it (next section).

**Where the bytes are** (entry and Office chunks, minified, by source map, on 6721880e1, whose web differs from ac3c62e3a's only by
t-6510): the generated protobuf code `src/gen/agora.js` 1.19 MB (29% of the JS; `scripts/gen-ts.sh` already drops verify, convert,
delimited and type URLs), three.js 432 kB (Office chunk only), react-dom 207 kB, then the window's own modules, none over 55 kB. The
entry chunk carried both `web.ftl` files raw (en 302 kB, tr 320 kB) until t-6517, which left English in it and made every other
language a chunk of its own. From 7d1b1984b to v0.3.68 the entry chunk grew 696 kB raw (166 kB gzip): the protobuf code 161 kB, the
flows UI about 45 kB, smol-toml 11 kB and many features' few kB each. From v0.3.68 to 6721880e1, 83 kB raw, spread thin (the Office's
t-6313 and t-6314 steps 15 kB, the rest 1 to 6 kB a feature).

**First load against the 1.5 s budget** (`vite preview` of each build, headless Chromium on blackview's GPU, 1440 × 900, ms from
navigation to the first element drawn, medians of 3 to 7 rounds; load average 11 to 13 from cargo gates, so runs of one build differed
by up to 2×). At full CPU every case was within budget: sign-in 444 to 505 ms cold (one run of 6721880e1 read 980), the demo window 438 to 641 cold, 108 to 245
cached. With the CPU throttled 4× (a slow laptop's proxy) the sign-in screen stayed under 1.5 s (1155, 1265, 1346 cold) but the full
window did not: 1788, 1899 and 1986 ms cold and 837, 968 and 1122 ms cached for 7d1b1984b, v0.3.68 and 6721880e1, over 1.5 s and 500
ms and growing with the entry chunk. Loading only the chosen locale (t-6517) is the first cut. The protobuf code, measured next
([t-6563](../reviews/2026-12-12-protobuf-first-load.md)), costs about 100 ms at 4× and 43 ms at 1× to load, and is 99 kB of the entry
chunk's gzip bytes. Splitting it so the first paint loads only what the snapshot and the event stream reach takes 37 to 85 ms off the
demo window's ready time and 93 to 140 ms off the sign-in page's at 4×, with the decode unchanged. Its first cut: `scripts/gen-ts.sh`
no longer generates the hub-to-hub standby's `replica.proto`, which the window never uses: 19.7 kB of the entry chunk raw and 1.7 kB
gzip.

### The demo data is a chunk of its own (t-10828, 2026-12-19)

`fixtures.ts` holds the demo page's, the gallery's and the development page's sample data. A window with a session never shows it,
but the window imported it, so every such window loaded it. Now `demoData.ts` loads it as a chunk of its own: before the first paint of
a window without a session and of the gallery (`windowMain.prepareWindow`, beside the language), and when a window whose session ended
(Lock, a refused token) is asked for it, drawing again once it is in. Measured with `npm run build` on f830c5e14, a clean export each:
the window 760,245 to 754,410 gzip (−5,835), a window opened with a session 943,649 to 937,854 (−5,795), the sign-in entry 183,404
to 183,444, the whole app as embedded 1,745,323 to 1,748,249 (the separate chunk costs its own compression context).

Also tried and not taken: loading four rarely opened parts (the theme editor, the plugins dialog, the catalog, the clipboard dialog)
on demand. The window's own figure fell 12.6 kB, but the bundler moved the modules those parts share with the window (the layout engine, the
keyboard code, about 17 kB by source map) into the sign-in entry, which grew 9.2 kB, so a window opened with a session fell only
3.4 kB and the whole app grew 12 kB. A part split off the window must not share much with it.

### Gallery samples load only in the gallery (2026-12-24)

A direct gallery address loads `galleryScreens` alongside the demo data before the first paint in `windowMain.prepareWindow`.
Navigating there later starts both loads together. The gallery, panel, Settings and GitHub samples use the components the window
already has through `galleryParts`. Importing them all again from the lazy module split the window into 52 chunks and erased the
saving. Passing them in keeps the window at 37 chunks. The Machines page and normal Settings routes still load as before.

Measured with `npm run build` on the same private export before and after the split. The window fell from 775,182 to 761,354 bytes
gzip, the sign-in entry went from 202,967 to 202,970 and the two together fell from 978,149 to 964,324. The whole app as embedded
grew from 1,838,574 to 1,839,627 bytes. The budgets stay the same. `scripts/e2e-first-load.mjs` checks the gallery fetches on
Home, on navigation and on a direct load at desktop and phone widths.

### Three rarely first parts on demand (t-12050, 2026-12-20)

The Jobs view (848cfdf54) left the window at 768,973 of 776,000 gzip. Measured with `vite build` on 848cfdf54, a clean export, one
part at a time (a window opened with a session, gzip; it was 956,127):
- **The Turkish error words** (`locales/tr/errors.ftl`): they were in every window, though only a Turkish one reads them. Now they come in
  one chunk with Turkish's `web.ftl` (`localeTr.ts`), so they are in before a Turkish window first draws, and `net/errorText.ts` says an
  error in English until then. −10,820.
- **The theme editor and the catalog** (`ThemeEditor`, `ThemeCatalog`, `CatalogGallery`): loaded when Settings → Appearance's editor or
  catalog, or the Theme panel, opens, with the loading shape of `settings/DeferredSettings.tsx`. The theme dialogs and the keyboard code
  stay in the window, since Appearance's sync row uses them. −8,593.
- **A machine's Jobs** (`MachineJobs`): loaded once a node offers `job.v1` (`preloadMachineJobs`, from App), and once in, drawn at its
  first render. A page that draws jobs before that keeps their place (the head and the rows' height). −1,889.

Together 956,127 → 934,825 (−21,302). The size check's window figure fell 30,119, but about 9 kB of that moved, not left: the
layout and keys chunk the sign-in entry already loaded is now inside the entry's own file, so the entry's figure rose 8,817 for bytes it
downloaded before as well. The whole app as embedded grew 3,961, to 1,775,829.

Tried and not taken: the Map (`FleetMap`) on demand. It made a window opened with a session 2,552 heavier and the whole app 12.5 kB,
because the bundler split the code the Map shares with the window into chunks of their own. As the earlier attempt found, a part split
off the window must not share much with it, and that is measured per part.

### Shared locale ids and unused decoders (t-11867, 2026-12-20)

The 61 production files on 0e6fe03ef had no byte-identical copies or source maps. The demo and
gallery use the fixtures, and the two Inter files cover different character sets. The table shows
the largest six files by embedded size and totals for all files, including lazy chunks. Sizes are
bytes. Gzip uses level 9. The embedded budget counts the smaller of raw and level-9 raw deflate per file.

| File | Raw before | Gzip before | Embedded before | Raw after | Gzip after | Embedded after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| windowMain | 1,432,084 | 406,556 | 406,538 | 1,432,085 | 406,566 | 406,548 |
| Office | 775,397 | 204,243 | 204,225 | 775,397 | 204,246 | 204,228 |
| index | 649,934 | 187,444 | 187,426 | 649,712 | 185,961 | 185,943 |
| TerminalView | 547,763 | 144,606 | 144,588 | 547,763 | 144,608 | 144,590 |
| teamActions | 1,181,910 | 109,088 | 109,070 | 956,694 | 97,694 | 97,676 |
| web | 364,227 | 98,451 | 98,433 | 251,163 | 67,379 | 67,361 |
| Total | 6,709,919 | 1,796,785 | 1,795,652 | 6,365,835 | 1,751,069 | 1,749,936 |

The build saves 45,716 embedded bytes. Window gzip fell from 767,296 to 754,137 and entry gzip from
187,444 to 185,961. The build shares 5,489 web and 254 error message ids across languages. English
holds the ids in source order. Each translation stores its values in that order and reconstructs the
Fluent text when loaded. Duplicate ids fail the build. A translation with missing or extra keys keeps
its full text for per-key fallback, so the size saving for that file disappears until the key sets match.

The build now follows generated decoder calls from incoming message types separately from the encoder
walk below. This keeps all nested types and oneof alternatives. Use direct `Name.decode` and `Name.encode`
references in app code so the scan sees them. When adding an incoming root, include it in the independent
schema walk in `apps/web/pruneEncode.test.ts`.

Of 565 decoders, 333 remain byte-identical before bundling. A 231,586-byte Snapshot with 3,000 synthetic
agents took 1.964 to 1.855 ms per decode (median) and 2.552 to 2.517 ms (p90) on blackview, Node 24.24.
Two copies of the old build measured 1.864 and 2.001 ms median, so the difference is within run-to-run
variation. Each of the four versions ran in 32 fresh processes in alternating forward and reverse order
on one CPU, with 50 warmup decodes and the median of seven batches of ten per process. A browser test
overlapped the tail. The first 24 processes per version measured 1.898 to 1.851 ms median.

### The window encodes only what it sends (t-7222, 2026-12-15)

`pbjs` writes an `encode` for every message, and tree shaking cannot drop one: each is assigned onto its class. The window sends
five message types (`CommandRequest`, `Subscribe`, `RelayCredit`, `Ping`, `TaskChanged`) and sizes held events with `Event`, so
`apps/web/pruneEncode.ts` (a build-only Vite plugin on `src/gen/agora.js`) keeps the `encode` of those and of the messages they
carry (340 of 534 classes) and drops the other 194. It reads the app's own code for `Name.encode(` calls and fails the build when one
names a class it dropped, or when it finds none, so a new message the window sends is never lost silently. At that step decode was untouched. The
scripts and tests that import `src/gen/agora.js` directly still have every `encode`.

Measured on 157c11783, a clean export each: the whole app as embedded 1,571,583 to 1,553,822 (−17,761), the window gzip 721,978 to
704,201 (−17,777), the entry unchanged. Removing every `encode` would have saved 44,468; what is left needs `Event.encode`, used
for the early-held byte bound that mirrors the hub's (`holdEarly`), and the commands' nested messages. Also tried and not worth it:
dropping `create` (−287 B, the repeats compress), re-encoding `oak.webp` (already about quality 80; −13 kB costs visible grain),
unused CSS rules (about 3 kB) and unused locale keys (about 3.5 kB a language, most keys are built from a prefix).

### Only the chosen language is loaded (t-6517, 2026-12-12)

English is the source and the fallback, so its messages stay in the entry chunk; Turkish (and any later language) is its own chunk
(`web-*.js`, 320 kB raw, 89 kB gzip), loaded when it is chosen. `main.tsx` draws nothing until `languageReady()`, so a window in
Turkish never shows English first: in every measured round the page's `lang` was already `tr` when the window first drew into
`#root`. A language chosen later is drawn once its chunk is in; one that cannot be loaded leaves the window in English.

The entry chunk went from 1,059,558 to 888,290 bytes gzip (−171 kB, −16 %; raw 4.52 to 3.90 MB): Turkish left it, and so did a second
copy of English. `SOURCES[lang] ?? webEn` was the string's second use, and the minifier writes a string constant out at every use, so
the chunk had carried English's 302 kB twice (found by agent-42, t-6569); `check-web-size.mjs` now fails when a language's `web.ftl`
is in the built app other than exactly once. The entry budget went from 1,100,000 to 935,000 and the whole app's as embedded from
1,660,000 to 1,580,000 (it is now 1,504,588), each about 5 % over, so the room the change made is not spent unseen. An English window
transfers that much less (1106 to 1018 kB at first load before the duplicate went, served as the hub does since t-6524); a Turkish one
transfers less too, in one more request after the entry chunk runs (the Turkish chunk is 89 kB gzip). The first-load times (headless
Chromium, CPU throttled 4×, loopback and 20 Mbit/s, en and tr) did not separate from the noise on blackview: load average 7 to 17 from
other agents' builds, and two runs of one build differed by up to 80 %. Same pixels: the Docker visual regression 26/26 at 0 px, and
sign-in, Home and Settings in Turkish and English, dark and light, identical between the builds before and after.

### The sign-in without the theme packs' rules (t-18969, 2027-01-01)

One call in the entry listened for the theme packs another tab keeps, and reading a pack needs the rules of layouts, commands and key files,
so the sign-in downloaded all of them. The call is in the window's chunk now (`windowMain.tsx`), where the packs are read.
`entryParts.test.ts` holds the entry to that. Gzip, `vite build` on WHITE: the entry 203,525 → 198,059, the window 721,598 → 726,168, both
together 925,123 → 924,227.

### A rarely opened card brings its own words (t-15510, 2026-12-25)

A card that few windows ever open, and only under a condition the hub states, keeps its words in a file of its own,
`locales/<lang>/<card>.ftl`, next to `web.ftl`: the card's lazy chunk imports both languages raw and hands them to `addWords` (`i18n.ts`)
before it draws. Neither the sign-in nor the window then carries them; `t()` is unchanged, a missing key falls back to English, and a key
that `web.ftl` also has is refused by `i18n.test.ts`. The first is the public-name card (`ReachProxy`, `reach-proxy.ftl`). Use this way,
not a second one, for the next such card, and add its file to `check-web-size.mjs` (once in the built app) and `i18n.test.ts`.

**The page of one machine and the 3D Office do the same** (t-15541, 2026-12-26): `device.ftl` (247 messages, `DevicePage`) and
`office.ftl` (159, the Office). The entry had 150 bytes left under its line, and 99 kB of it were all the English words of the window,
of which the sign-in screen uses about 109. The words are inside the part's own chunk, both languages together, so a part never waits for
them and never shows English first; a window left open over an update that asks for a part of the old build gets what it got before for
the code itself. Comments are left out of these files at build time.

| gzip bytes | before | after | line |
|---|---|---|---|
| entry (the sign-in screen) | 206,850 | 200,770 | 207,000 |
| the window | 771,228 | 771,208 | 776,000 |
| a window opened with a session | 978,078 | 971,978 | 987,000 |
| the Office's chunk | 205,067 | 209,919 | 221,000 |

`partWords.test.ts` follows the imports from the window's start and from every part that loads later, and fails when code that can run
without a part's words names one of them. It sees keys written out and keys built from a fixed beginning; a key that comes whole from
data is not seen, except a manifest's label, which it refuses.

**The Activity log too** (2027-01-01): `audit.ftl` (278 messages, `AuditPage`, which opens from Settings, a link or the command palette).
The entry stood about 500 bytes over its line. Only the log's name and its link stay in `web.ftl`.

| bytes | before | after | line |
|---|---|---|---|
| entry (the sign-in screen), gzip | 207,508 | 203,529 | 207,000 |
| a window opened with a session, gzip | 929,035 | 924,998 | 987,000 |
| the whole app as embedded | 1,911,441 | 1,913,192 | 1,920,000 |

**Two things nobody used** (t-18936, 2027-01-01). The 3D library's renderer carried its headset part (VR and AR); the build puts an empty
one in its place (`threeXr.ts`), and stops when a new three writes it another way or asks it for more. The plugin frame's loader was
shipped with its comments; the build takes them and the white space out (`frameLoader.ts`), and changes no name and no check, as it is the
border a plugin runs behind. The Office and its renderer went from 193,353 to 189,638 bytes gzip, the whole app as embedded from 1,913,594
to 1,908,170 of 1,920,000. The Office's first picture of the demo is the same pixel for pixel.

**Set up a flow too** (t-18969, 2027-01-01): `flow-setup.ftl` (199 messages: the dialog, its editor and its templates, `setupWords.ts`).
What the Flow page, the board or a refusal also says stays in `web.ftl`. The entry went from 198,308 to 194,889 gzip, a window opened with
a session from 924,694 to 921,283, the whole app as embedded from 1,908,038 to 1,910,127. `check-web-size.mjs` now also prints the chunks
the entry imports (13,577 bytes), which the sign-in downloads too and no budget counts.

**The card design dialogs too** (t-18969, 2027-01-01): `card-design.ftl` (165 messages, `CardThemes`). What a card itself, the View menu,
Settings or a failed save says stays in `web.ftl`. The entry went from 194,889 to 192,977 gzip, a window opened with a session from 921,283
to 919,517, the whole app as embedded from 1,910,127 to 1,911,846.

### The sign-in screen is its own entry (t-6575, 2026-12-12)

The entry chunk draws what every page needs first (the safe-mode key, the theme, the desktop app's zoom keys, the
chosen language) and then, in a browser with no session, the sign-in screen by itself (`signInRoot.tsx`): the form, the passkey, the
notices and the language picker, the same flow the window uses after a lock (`useSignInFlow`). The window is a chunk of its own
(`windowMain.tsx`), fetched once the form has painted (two frames, then idle time) so it is usually in before the code is typed, and
drawn when the sign-in stored its session. A browser with a session, and the demo and gallery pages, load the window at once. A window
chunk that cannot be loaded (a hub updated while the screen was open renames it) is tried again at the sign-in, and if it still fails
the screen says the window's own words for a missing part (t-5444: "Agora was updated. Reload to continue.", with Reload); nothing
reloads by itself. The
command palette is not on the sign-in screen; it never was (Ctrl+K there opened nothing). The kit's parts are imported by file on the
sign-in screen, since its index would bring every agent's icon (59 kB) into the entry; and `whereOf` and the desktop app's `invoke` got
modules of their own (`keys/where.ts`, `net/desktopShell.ts`), since the zoom keys reached the protobuf code through the notification
code.

| Chunk, gzip | Before (d240312f6) | After |
| --- | ---: | ---: |
| Entry (`index-*.js`) | 888,511 | 196,770 |
| The window (`windowMain-*.js`, `links-*.js`, the runtime) | in the entry | 696,571 |
| A window opened with a session (both) | 888,511 | 893,341 |
| The whole app as embedded | 1,504,806 | 1,510,423 |

First load on gmktec-ubuntu, headless Chromium at 1440 × 900, CPU throttled 4× unless said, served gzip and `no-store` from loopback
(and throttled to 20 Mbit/s with 40 ms round trips where said), ms from navigation to the element named, medians of 15 interleaved
rounds (11 on the throttled network):

| Page | Before | After |
| --- | ---: | ---: |
| Sign-in, to the form | 837 | 414 |
| Sign-in, to the form, 20 Mbit/s | 1214 | 535 |
| A window opened with a session, to the shell bar | 1018 | 814 |
| The same at full CPU | 327 | 248 |
| The same, 20 Mbit/s | 1427 | 1431 |
| The demo window, to its agents | 1142 | 968 |

A window opened with a session is not slower: less runs before its first paint, and on the throttled network the second request (the
window's chunks, after the entry has run) costs what the smaller parse saves. `scripts/e2e-first-load.mjs` checks the order at 1440 ×
900 and in the phone frame: the sign-in screen without the window, the window's chunk fetched once and after the form's first paint,
the window after the sign-in, and no sign-in screen after a reload with the session stored. The budgets are about 5 % over the entry and
the window; both together keep the 935 kB the entry alone had. Same pixels: the Docker visual regression 26/26 at 0 px.

### The hub sends the window's files cached and gzip (t-6524, 2026-12-12)

Up to t-6524 the hub sent every file of the window raw, `no-cache` and with no validator, so each load and reload of a window on
another machine downloaded the whole app again: 4.5 MB of entry chunk before anything parsed. Now a file under `/assets/` (named by
its content's hash) is `public, max-age=31536000, immutable`, and a file the binary stores deflated goes out gzip, framed from the
stored stream (nothing is compressed at request time; the binary is unchanged). index.html, the plugin frame page and every other path
stay `no-cache`, so the next load after an update gets the new index.html and with it the new names.

Measured on blackview: the live hub (0.3.69) before, and a hub built from this change after, both on loopback; headless Chromium
with the hub's key pinned (`--ignore-certificate-errors-spki-list`, so its cache works over the hub's own certificate), the network
throttled in Chromium, medians of 3 rounds, ms from navigation to the first element drawn, and the bytes it transferred:

| Window | Network | Before, first load | After, first load | Before, reload | After, reload |
| --- | --- | ---: | ---: | ---: | ---: |
| Sign-in | 20 Mbit/s, 40 ms | 2970 ms, 4780 kB | 915 ms, 1103 kB | 2423 ms, 4780 kB | 196 ms, 1 kB |
| Demo window | 20 Mbit/s, 40 ms | 2534 ms, 4780 kB | 1042 ms, 1103 kB | 2417 ms, 4780 kB | 279 ms, 1 kB |
| Sign-in | loopback | 633 ms | 529 ms | 268 ms | 139 ms |
| Demo window | loopback | 563 ms | 532 ms | 289 ms | 213 ms |

At 20 Mbit/s a remote window's first load is now within the 1.5 s budget and its reload within 500 ms; the reload transfers only
index.html. curl against the built hub: the entry chunk is 1,057,614 bytes gzip for 4,525,272, and gunzip gives the built file byte
for byte. WebKit (Playwright's 2388 build, the stand-in for WebKitGTK in the Linux desktop app) loaded the window from the gzip files
with no error.

### The desktop app on macOS (M2.5 performance gates, 2026-12-04)

The app is a release build of the shell from `aa40f2361` with a test bundle id. Its hub and node are a scratch hub and node from a
release `agora` built from `4e36b824b`, whose web and crates are the same; the window is served from `apps/web/dist`. Three shell and
three fake chat agents ran on that node. The machine was an Apple M4 (10 cores, 24 GB, macOS 27.2.1), its screen locked, with a
load average of 1.7 to 5.7 (the other session on the Mac was idle; the numbers name the load of each run).

The app ran with a window driver that is built in for local checks only and is never committed: it reads the page with WebKit's own
`evaluateJavaScript` and needs no OS permission. "Cold" is a fresh launch after quitting the app with the app's web cache deleted
(`~/Library/Caches/<id>/WebKit`); the file cache was not purged, since that needs sudo. "Cached" is a fresh launch after quitting,
with the web cache kept.

**Start: launch → first useful paint.** The first useful paint is the hub page's last largest-contentful-paint, counted from the
moment the program was started. The page records it while the screen is locked. Nine launches each:

| Measure | Cold: median / worst (best) | Cached: median / worst (best) | Budget |
| --- | --- | --- | --- |
| launch → the hub page starts loading (shell, tunnel, the hub's certificate checked) | 255 / 276 ms (249) | 251 / 256 ms (248) | — |
| first contentful paint | 352 / 376 ms (347) | 348 / 353 ms (344) | — |
| **first useful paint** (last largest-contentful-paint) | **443 / 448 ms** (413) | **420 / 445 ms** (409) | ≤ 1.5 s cold, ≤ 500 ms cached: ok |
| the agent list seen by the driver (a poll every ~170 ms, so coarse) | 461 / 509 ms | 435 / 514 ms | — |

The cache saves little here, because the hub is on loopback. Most of the time is before the hub page loads: the app's start, its own
screen, and the tunnel's check of the hub's certificate.

**Idle: CPU and memory.** The window was made visible behind the lock: WebKit's occlusion detection was off, the window was hidden and
shown again, and `document.visibilityState` was `visible`. The layout was seeded, then 15 s of settling, then 60 s measured. CPU is the
CPU time of the app and of the WebKit processes it started (page, GPU, network), over the wall time, as a share of one core. Memory
is their resident sizes added up; that counts shared framework pages more than once, so it is an upper bound. Three launches:

| Layout | CPU: median / worst (runs) | Resident memory: median / worst | Of which |
| --- | --- | --- | --- |
| 1 pane, a shell terminal | 0.55 / 0.60% (0.45, 0.55, 0.60) | 413 / 414 MB (389) | app 103 MB, page 180–202 MB, GPU 31–34 MB, network 24 MB, two small WebContent processes 32 and 17 MB |
| 6 panes: 3 terminals, 3 chats ([screenshot](../screenshots/desktop-perf-six-panes-light.png)) | 0.50 / 0.73% (0.42, 0.50, 0.73) | 475 / 510 MB (445) | app 120 MB, page 209–273 MB, GPU 39 MB, network 26 MB |

There is no budget for the client's idle CPU or memory. The node's budget (≤ 1% idle) is met here by the app with six panes, cursors
blinking. Nothing was missed, so nothing goes to follow-ups. Not measured: frame times in the app (the "Many panes" figures are
Chromium's), and a first launch after a reboot.

### A write into a terminal whose program ended (t-814 follow-up, 2026-12-03, Linux 7.0)

A prompt, a paste or a person's keys are written to the terminal's master on the terminal's input line (or the caller's thread for
keys). When the program does not read, the write blocks; measured with a 270 KB write of lines into `sleep`, the blocked writer is
**not** woken when the program ends: not by its end (reaped or not), a `SIGHUP` to its session, closing the master from another thread,
or `tcflush`. Afterwards `poll` reports `POLLHUP` and a non-blocking write gets `EAGAIN`, but a blocking write sleeps on forever (one
thread per terminal that hung). Polling before each chunk does not close it (`POLLOUT` was reported once while the next write still
could not go), and `O_NONBLOCK` on the master is shared with its reader (and the holder's copy). A signal does end it: with a handler
installed without `SA_RESTART`, `write(2)` returns the count written (15,872 bytes in the probe). On macOS (27.2.1, arm64, measured by
mac/agent-40 with the same probe, twice) the blocked write returns `EIO` by itself when the program ends (after 1,022 bytes, the size
of its input queue), so the signal is needed on Linux and harmless on macOS.

So `agora-platform`'s `WriterSlot` (unix.rs, used by `unixhold.rs` too) records the writing thread, and the terminal's end (the reader
sees it, or the child is reaped, or the node lets a held one go) makes later writes fail at once and sends `SIGURG` with
`pthread_kill` to that thread only, every 20 ms up to 5 s, until it has left the write. Why `SIGURG`: its default action is to ignore,
and nothing in Agora or its dependencies uses it (no out-of-band socket data, no `F_SETOWN`, no `O_ASYNC`; `signal-hook` only names it);
the no-op handler is installed once, by the first terminal the node starts, only in the node's process. Why no `SA_RESTART`: a
restarted write would block again. A `SIGURG` sent to the whole node from outside costs at most an `EINTR` in one thread: std's
`read_exact`, `write_all`, `read_to_end`, `read_line`, `accept`, `connect`, `waitpid`, `sleep` and its locks retry it, tokio's
reactor does, and the node's own loops on sockets retry it (the PTY readers, the control server and client, the preview relay, the
record fetch); reads of regular files are not interrupted.

Hot path: the writer stores and loads atomics around its `write(2)` (no lock, no allocation; the thread id is cleared before it leaves
and it waits only while a signal to it is being sent). Keystroke to echo, `agora-bench footprint` p95 on blackview, three runs each:
0.040 / 0.048 / 0.040 ms before, 0.039 / 0.040 / 0.040 ms after.

### The standby's head per events frame on macOS (t-3157, 2026-12-06, `6697770ef`)

A standby whose hub agreed on `hub.replica.head.v1` (ADR-0086 Amendment D) writes its `head` file after each committed events frame
(`Copy::stream_head`): the file is written and synced, then renamed over the old one, and `agora standby` makes the rename durable
by syncing the folder too (`rename_replace_durable`). On macOS, std's `sync_all` is `F_FULLFSYNC`. The frame's own commit does not
sync: the copy's SQLite runs WAL with `synchronous = NORMAL`. So this head is the only sync per frame, not a second one.

Measured on mac: Apple M4 (Mac16,12), macOS 27.2.1, APFS on the internal SSD, release build, scratch `TMPDIR` on that disk. Three
runs each; the ranges are across runs.

- Per frame, the copy alone (`standby_client::tests::head_cost_per_frame`, ignored, run by hand):

| Frame | Head off | Head on (file synced) | Head on, folder synced too (as `agora standby`) |
|---|---|---|---|
| 1 event | 24,000–40,000 frames/s, p95 0.03–0.06 ms | 205–215 frames/s, p95 5.1 ms | 123–134 frames/s, p95 9.0 ms, p99 10.0 ms |
| 50 events | 3,900 frames/s (196,000 events/s), p95 0.5 ms | 176–192 frames/s (8,800–9,600 events/s), p95 6.0 ms | 107–116 frames/s (5,300–5,800 events/s), p95 10.0 ms, p99 11–12 ms |

- End to end, the hub to the standby's acknowledgement (`standby_client::tests::standby_lag`, ignored; `AGORA_STANDBY_HEAD=1` for
  head on; its copy renames without the folder sync): 5,000 events at once are committed at 23,400/s with the head off and 21,500/s
  with it on, lag p99 194 ms and 197 ms. The hub puts every event waiting into the next frame, so a slower frame makes the next one
  bigger rather than making a queue. The 30/s row stays far inside the target, p99 107 ms off and 157 ms on. On this Mac its emitter
  ran at about 6/s, since its 33 ms sleeps overslept, so that row says little about the head.

The head costs about 9 ms per frame on APFS, and caps one-event frames near 125 a second. It does not cap events a second, because
frames grow under load. Against the stream's 5 s lag target ([hub replication](hub-replication.md) section 10) and blackview's peak of
30 events a second, it does not matter, and the head stays as it is. Keeping it in the copy's database, in the events' own transaction,
would remove the cost: the head and its events would commit, or be lost in a crash, together. That is the change to make if a
standby's frame rate ever nears the cap. The Linux numbers follow.

### The standby's head per events frame on Linux ext4 (t-3157, 2026-12-06, `ba8408bb8`)

The same two tests on gmktec-ubuntu: AMD Ryzen 7 PRO 6850H (16 threads), Samsung MZVL21T0HCLR NVMe, ext4 (`rw,relatime`), Linux
7.0, release build, scratch `TMPDIR` on that disk. std's `sync_all` is `fsync(2)` here. Three runs each. Each run started only once
the 1-minute load was under 8, but the machine and its disk are shared: other agents' builds and other projects' tests ran meanwhile.
The ranges are across runs.

- Per frame, the copy alone (`head_cost_per_frame`):

| Frame | Head off | Head on (file synced) | Head on, folder synced too (as `agora standby`) |
|---|---|---|---|
| 1 event | 6,300–7,200 frames/s, p95 0.08–0.09 ms | 99–128 frames/s, p50 6.6–12.0 ms, p95 12.5–13.6 ms | 48–66 frames/s, p50 12.9–23.1 ms, p95 24.7–25.8 ms, p99 27–33 ms |
| 50 events | 1,000–1,470 frames/s (50,000–73,000 events/s), p95 0.8–1.2 ms | 88–121 frames/s (4,400–6,100 events/s), p95 12.3–15.3 ms | 50–66 frames/s (2,500–3,300 events/s), p95 24.4–25.8 ms, p99 26–37 ms |

- End to end (`standby_lag`; `AGORA_STANDBY_HEAD=1` for head on):

| Row | Head off | Head on |
|---|---|---|
| 30/s for 10 s | lag p99 18–28 ms, max 56–62 ms | lag p99 32–35 ms, max 55–71 ms |
| 5,000 at once | 5,200–7,200 events/s, lag p99 112–196 ms | 5,100–5,700 events/s, lag p99 144–206 ms |

On this disk the head costs about twice what it costs on APFS. Each sync is about 6–12 ms, so a frame with the folder synced
takes about 13 ms (p95 25 ms), and one-event frames are capped near 50–65 a second. As on macOS, events a second are not capped:
frames grow under load, and 5,000 events at once still commit at about 5,000 a second. The 30/s row stays far inside the 5 s target,
at p99 35 ms. The decision stands: the head stays a file. Keeping it in the copy's database, in the events' own transaction, remains
the change to make if a standby's frame rate ever nears the cap.

### A terminal agent's session file read for its Chat view (ADR-0168, t-5520 S2b, 2026-12-10, gmktec-ubuntu)

`agora-bench session-file --runs 7`, release build of S2b on `12ad9e46e`, Linux 7.0, 16 threads, on a busy machine (load average
about 6.3 from other agents' builds). The file is synthetic Claude Code (64 MiB, 16 695 lines, 11 925 pieces, escapes throughout and a
64 KiB tool result every 16th turn), written to a temporary folder for the node's phase and removed after.

| What | Median |
| --- | --- |
| Parsing lines into pieces (`agora_adapters::transcript`) | 476 MiB/s (best 482) |
| A subscription's first look (`TerminalChats::open`: back from the end until the ring's 500 pieces, into a chat board) | 22.4 ms |
| One tick that reads 1 MiB appended, into the board | 3.79 ms |

The first look runs on the subscription's own thread, never the connection's reader, so it delays no keystroke. A tick reads only
the agents someone follows, at most 1 MiB each, on the node's `agora-terminal-chat` thread: a tool that writes faster than 4 MiB/s is
read later, never all at once. Nothing of this touches the PTY read, the VT parser or the frame fan-out.

### The conversation's log (t-16198, 2026-12-28, gmktec-ubuntu)

`node scripts/perf-chat-log.mjs`: the real message view in a production build, Chromium, 5,000 made-up entries, on a machine that others
used too. "A piece" is one more piece of an answer, from the call to the end of the layout. The search's rows were taken in one run
(120 pieces); a search that sets every mark again for each piece cost 27.6 ms there, which is why the marks change only where the text did.

| What | p50 | p95 |
| --- | --- | --- |
| A piece, newest page drawn, no search | 5.8 ms | 6.9 ms |
| A piece while a search marks every message | 9.6 ms | 18.2 ms |
| A piece while a search finds nothing | 8.5 ms | 10.3 ms |

A letter typed into the search takes 64 ms the first time (every message is folded once) and 6 to 11 ms after that, and changes no element of the log.

### One call on a board of 19,000 cards (t-19270, 2027-01-01, Mac)

Agents call the project's board all day, and each call runs under the hub's lock. `board_call_measure` (ignored, in
`crates/agora-hub/tests/`) fills a board with 19,000 cards of about 2.1 KB each, then reads one card, claims it and gives it back. It
counts the live Rust memory a call needs beside what the hub already holds, at its peak, and the call's time. Release build; the same
numbers in both runs, the times of the later calls:

| Call | Before | Record written card by card | Cards shared with the undo copy | Rows compared one at a time | Only a page copied |
|---|---|---|---|---|---|
| A claim | 322 MB, 138 to 141 ms | 264 MB, 119 ms | 193 MB, 110 to 114 ms | 59 MB, 106 to 111 ms | unchanged |
| A card read | 140 MB, 24 ms | unchanged | 70 MB, 10 ms | unchanged | 2.4 MB, 1.5 ms |
| The first read after a start | 269 MB, 130 to 146 ms | 269 MB | 258 MB | unchanged | unchanged, 124 to 129 ms |
| The first claim after a start | 322 MB, 339 to 352 ms | 263 MB, 315 to 324 ms | 192 MB, 299 to 319 ms | 60 MB, 280 to 314 ms | unchanged |

The stored record is now written card by card into its one buffer, instead of from a list of all cards and a JSON tree of them. Its
bytes are the same: the store compares each card's with the row it holds.

A copy of the board is taken before every call, to go back to when the change cannot be stored. It now shares its cards with the
board, and a change makes only its own card new.

The store read all the board's rows, copied every card and put the record together a second time to see which card had changed. It now
reads one row at a time beside its card, and sees from the cards' places in the record that it would go together again.

A read copied every card and wrote each out as JSON, also those the answer had no room for. It now picks from the board's own cards and
copies those that go into the answer.

These are the needs of one call beside what the hub holds, not the hub's memory. The board itself stays, 63 MB here, and the first call
after a start reads all of it from the store. On Linux glibc also keeps what such calls freed, in an arena for each thread that made one.

Every window that opens, and every other reader of the hub's whole view, gets a copy of it under the same lock. The view's cards are shared
with its copies in the same way. Five windows opened at once on 19,000 cards that are not archived held 191 MB and now hold 6.7 MB until
their snapshots are sent, and the lock is taken for 1.2 to 1.7 ms instead of 10 to 18. What each window is then sent is built as before.

### Only the cards that changed are stored (t-19419, 2027-01-02, Linux)

A claim held the hub's lock for about 170 ms on a board of 19,000 cards: 62 to write the whole board as text and 100 to take that text
apart again and compare each card with its row, for one row written. A key needs the same lock up to three times on its way (its audit
target, its audit minute before and after), so it waited for one call in turn, and for three when calls came without a pause.

The hub now keeps which cards the rows were written from. The board's cards are shared, and a change makes only its own card new, so a
card that is still the same one is the same text. Header and changed cards go into the same transaction as before. Anything else that
wrote the rows, a failed write and a start make the next write a whole one. Release build, made board, calls from 24 threads in turn,
40 agents, runs before, after, after, before:

| | Before | After |
|---|---|---|
| A board call, one a second, p50 and longest | 182 to 191, 236 to 243 ms | 7.2 to 7.7, 10.5 to 11.2 ms |
| A board call, without a pause, p50 and longest | 167 to 172, 192 to 204 ms | 4.1 to 4.4, 6.6 to 7.3 ms |
| A key beside calls one a second, p50 and longest | 180 to 191, 235 to 243 ms | 5.9, 10.9 to 11.2 ms |
| A key beside calls without a pause, p50 and longest | 504 to 536, 821 to 897 ms | 6.2 to 9.2, 12.6 to 14.1 ms |
| A key with no call, p50 | 0.4 ms | 0.5 ms |

These two were measured on the first version of this change, before its last small steps. In 75 s of calls without a pause (223 claims
before, 9,870 after) the longest key was 989 ms before and 61 after, its p99 853 and 43. The hub's memory after such a minute, two
minutes later: 272 MB before and 170 after; without the call that gives memory back (t-13492 above) 566 and 379, of which 333 were
there before the first of these claims, from filling and loading the board.

The first claim after a start loads the board under the same lock and then writes it whole. These figures are not
from the Mac above but from Linux (Ryzen 7 PRO 6850H, release build, 2027-01-02). Seven starts a run, two runs each way, on rows a hub
wrote itself (medians; the made board's own rows, which no hub wrote, made it 0.7 to 0.9 s, since all of them are then
written anew). Since t-19456 the stored text is parsed once instead of three times and not copied:

| | Before | After |
|---|---|---|
| The first claim in all | 512 ms (478 to 577) | 336 ms (305 to 367) |
| Rows read and put together | 52 ms | 41 ms |
| The text copied, parsed and made into cards | 193 ms | 101 ms |
| What the log says beside it, each with a parse of its own before | 99 ms | 6 ms |
| The board as text, then compared and stored | 65 and 102 ms | 47 and 102 ms |
| Letting go of what was parsed | in the lines above | 15 ms |
| The rest of each start | 8 ms | 2 ms |
| The process's largest memory meanwhile | 310 MB | 268 MB |

Each line is a median of its own, so the lines do not add up to the first one exactly.

What is left happens once a start on a board of this size; to read and parse outside the lock was weighed and not taken for it.

### Hub process memory under 19,000-card load (t-19183, 2027-01-01, Linux)

A fresh scratch hub on Linux (release binary of round 93, `hub.db` 76.7 MiB, 19,000 shared-board cards of ~2,260 B each,
five enrolled node links via `agora-fake-agent`, no windows, `nice 19`, `/proc/PID/clear_refs = 5` before each case, 2 quiet minutes after
each run). T1 runs 200 concurrent `task_list` calls (40 per link); T2 runs 200 concurrent `task_claim` + `task_release` pairs (40 per link
on distinct tasks `t-10..t-14`); `T2_arena1` repeats T2 with `MALLOC_ARENA_MAX=1`. Measured with a scratch script. All runs stayed at 0 kB
swap and 24 FDs.

| Case | before peak / quiet / time | two steps in peak / quiet / time | round 93 peak / quiet / time |
|---|---|---|---|
| T1 (200 `task_list`, run 1) | 1,092.8 / 1,081.6 MiB / 25.4 s | 673.7 / 662.3 MiB / 15.0 s | 249.0 / 249.3 MiB / 7.9 s |
| T1 (200 `task_list`, run 2) | — | 632.4 / 621.2 MiB / 13.8 s | 244.7 / 245.0 MiB / 6.1 s |
| T2 (200 claim+release, run 1) | 2,650.1 / 2,569.1 MiB / 127.9 s | 1,287.9 / 1,206.4 MiB / 82.8 s | 376.8 / 335.1 MiB / 70.3 s |
| T2 (200 claim+release, run 2) | — | 1,018.3 / 937.1 MiB / 83.3 s | 354.5 / 314.5 MiB / 66.0 s |
| T2 (`MALLOC_ARENA_MAX=1`) | 428.6 / 347.3 MiB / 117.5 s | 275.6 / 194.0 MiB / 84.9 s | 232.7 / 192.6 MiB / 65.4 s |

Peak memory fell 77% for T1 and 86% for T2 (87% quiet) versus before, and `T2_arena1` dropped to 192.6 MiB quiet (45% below before).
With T2 down from 2,650 MiB to 355–377 MiB peak (and 233 MiB under `MALLOC_ARENA_MAX=1`), no further step is planned.

## 2. Tactics

### Data path
- **Terminal bytes are not events.** They flow on their own streams, are relayed by the hub without decoding
  or storing, and use shared buffers (no copies per client).
- **Direct path** (ADR-0023, accepted, not built: terminal streams go through the hub relay, which meets the budgets on one machine and over a LAN; M3.8, "Through the hub relay on one machine"): when a client can reach a node directly (same machine or LAN), terminal
  streams and file transfers go client ↔ node; the hub keeps control, auth, and state. This removes the
  hairpin when the hub runs far away.
- **Input beats output.** Keystrokes and approvals ride the highest-priority stream; output is chunked small
  so it never queues ahead of input.
- **Per-client backpressure.** A slow client gets coalesced updates (latest frame wins); it never slows other
  clients, the hub, or the node.
- **Hidden means cheap.** Terminals nobody is viewing are still parsed on the node (for detection) but produce
  no rendering or network traffic beyond state changes.

### Latency hiding
- **Predictive local echo** for remote terminals (in the spirit of mosh): the client shows typed characters
  immediately, underlined until confirmed, and reconciles with the real echo. Disabled automatically in
  password prompts and full-screen applications where prediction is unreliable.
- **Local-first client.** The client keeps a full local store built from the snapshot plus events. Navigation,
  filtering, and search read only local state; the network is never on the click path.
- **Optimistic commands.** UI reflects intent immediately (for example "stopping…"), then confirms or rolls
  back with a localized error.
- **Prefetch.** Hovering or keyboard-selecting an agent subscribes to its terminal before the click.

### Rendering
- GPU-accelerated terminal rendering in the browser (WebGL or WebGPU renderer), one shared renderer per
  window, only visible terminals drawn.
- Terminal parsing for the browser in a Web Worker or WebAssembly, off the main thread.
- Virtualized lists everywhere: project tree, file tree, diff, mesh messages, logs.
- Animations are short (≤ 150 ms), GPU-friendly (transform and opacity only), and respect reduced-motion.

### Node and hub
- PTY reads on dedicated threads (ADR-0013); detection runs on changed regions only, with an adaptive interval.
- Terminal subscribe and resync capture the screen at the stream boundary and build the ANSI repaint after releasing the terminal lock.
  A subscription that asks for history (ADR-0100) also copies the cells of the newest scrollback lines under that lock, newest
  first, stopping at the count or near the 512 KiB cap; formatting them into kind 4 frames happens after the lock is released.
- Scrollback stored compressed in memory with a configurable cap.
- Hub projections are in memory. A node event's SQLite write, projection update and fanout run together on a blocking worker.
  Each hub admits one job at a time. A connection groups up to 16 immediately available events or 64 KiB per job and then waits
  for that batch before processing later frames. A larger event runs alone. Control frames, sequence gaps and acknowledgement
  boundaries preserve stream order.
- Event fanout uses subscription indexes (by project, node, agent) instead of filtering every event per client.
- HTTP requests that need a fresh proxy trust configuration share one file read on a blocking worker. Requests awaiting
  that read apply its result before checking proxy trust, and the cache is rechecked after two seconds.

## 3. Measurement and enforcement
- **Bench harness** (`just bench`): synthetic nodes and `agora-fake-agent` terminals producing scripted output,
  simulated clients, configurable RTT and loss. Each budget has a named scenario.
  Implemented so far (`bench/`): `channel-throughput` (bare channel floor), `pty-vt-throughput` (fake agent
  flooding one PTY into the VT backend) and `terminals-20` (twenty at once). They run unpaced and report the
  maximum the pipeline sustains, which must stay well above the 10 MB/s budget; on a development machine
  that is about 100 MB/s for one terminal and 240 MB/s in aggregate for twenty. Latency of these scenarios is checked against an absolute ceiling (1 ms, 10 ms and 20 ms; the measured values are
  about 50 us, 0.9 ms and 0.3 ms), not against the base build: on shared runners it moved by +13% to +116% on changes that
  cannot touch it, which is below the noise of code layout and neighbours. Throughput is stable and is gated relative to
  the base at the exact threshold for every scenario.
- **CI gate:** a reduced benchmark suite runs on every PR touching hot-path crates; a regression above 10% on
  any budget scenario's throughput, or a p95 latency above its ceiling, fails the build. Base and head are built on the same runner and measured alternately (three
  rounds each, best of each metric per side), so drift on a shared runner hits both sides alike. It runs when started by hand (AGENTS.md): `gh workflow run bench.yml --ref main` builds the base too, the latest `v*` release tag that is not the run's own commit, and fails on a regression over 10%; `-f base=<commit, tag or branch>` names another base (t-6745); a hot-path change still carries its own local benchmark result in the commit message.
- **Latency tracing:** every input and command carries timestamps per hop (client, hub, node, adapter) so the
  breakdown is visible, not guessed.
- **Performance HUD:** a developer overlay in the client (also usable by users as "connection details") shows
  per-hop latency, frame time, and stream backlog.
- **Profiles at phase exits:** CPU and memory profiles of node and hub under the capacity scenario are attached
  to the phase exit report.

### Starts that fork (t-2936, t-4600, 2026-12-08)

**Which starts still fork and briefly inherit descriptors** (agent-86, 2026-12-04; t-2936, 2026-12-06,
measured on blackview). A spawn with a `pre_exec` forks, and the child holds copies of every descriptor of the node, flock'd locks
and files open for writing included, until it execs: 3.0 ms median, 6.6 ms p99 at the live node's size today (49 MB resident, 51
threads), 6 to 7 ms and 12 ms at 120 MB, against 0.15 to 0.25 ms for std's `posix_spawn`, which copies no memory. t-2936 moved off
the fork what forked for no step of its own: the Codex probe at each Codex start (a bare name with a `PATH` of its own;
`agora_platform::command`), and `detach`'s descriptor loop (one `close_range`). On Linux a node now starts the terminal agents it
starts itself (when it has no holder) through `agora start-step` from its own image
([ADR-0160](../adr/0160-a-confined-agent-starts-without-forking-the-node.md) option (c), steps 1 to 3, t-3343), which copies no
memory, and its adapters, confined or not, the same way (step 4), and its flow checks (step 4c, t-10811: measured on gmktec at
the node's shape, 8.9 ms median through a fork, with another thread's mapping stalled 2.9 ms at p99, against 2.6 ms and 0.05 ms
through the step; 25 ms against 2.6 at 120 MiB). What still forks: the holder's own starts and its own start (a 3 MiB process,
1.4 ms), a terminal, adapter or flow-check start on macOS, and update/doctor's tests.
On macOS (t-4600, measured on the Mac 2026-12-08, the live node's
shape: 40 MB touched, 47 threads; p50 / p99 ms) the fork itself is cheap and does not grow with memory: 0.73 / 0.93 at 40 MB and at
120 MB. The window was the close-on-exec step: with no `close_range` it called `fcntl` on every number up to the soft
`RLIMIT_NOFILE` (65,533 calls on a node started from a shell), so an adapter start took 6.0 / 6.5 and a terminal start 6.6 / 7.0.
Since t-4600 the child marks only the descriptors the kernel lists as open (`proc_pidinfo(PROC_PIDLISTFDS)`, the loop kept as the
fallback): 0.70 / 0.87 and 1.17 / 1.42, at any limit. ADR-0160's start step is not ported to macOS: it would save at most the
fork's 0.7 ms. The step cannot simply go either: a descriptor left without close-on-exec reaches a program std starts with no
step, and macOS has no `pipe2` or `SOCK_CLOEXEC`. A raw `posix_spawn` with `POSIX_SPAWN_SETSID`, `POSIX_SPAWN_CLOEXEC_DEFAULT`,
`addfchdir_np` and the terminal opened by path does every terminal step but `RLIMIT_CPU` in 0.22 ms, checked by a probe, but std
cannot pass those flags: a child type of its own, only if a sub-millisecond window ever matters
(comms `log/2026-12-08-2350-macos-t4600-start-window.md`). A narrower `SPAWN_LOCK` would not
shorten a start's window, and the node starts agents one at a time under its supervisor's lock anyway; on Linux the lock is no
longer taken for a terminal start, whose pair is now close-on-exec from its creation (t-3337: a program started meanwhile with
`posix_spawn` no longer inherits it). `end_with_parent` would double the window in the node (about 15 ms median), so it stays out of
it.

### Measured through the hub and a real browser (Phase 3)

`node scripts/perf-browser.mjs` starts a hub and a node on one machine, signs in with headless Chromium (no GPU) and measures the
whole path: browser, TLS WebSocket, hub, node, PTY and back, with xterm.js (DOM renderer) drawing the result.

| Budget | Result | Note |
| --- | --- | --- |
| Keystroke → echo, same machine, ≤ 16 ms p95 | text on screen p50 2.6 ms, p95 14 ms; at the next frame p50 13 ms, p95 30 ms | 100 synthetic key presses 20 ms apart; the frame figure includes headless Chromium's software frame pacing |
| WebSocket round trip for a key (send → echo frame received) | 1.7 ms p50, 2.2 ms p95 | in the page, before xterm |
| Terminal snapshot after picking one of 20 agents, ≤ 150 ms | 50 ms p50, 50 ms p95 (12 of 12 picks) | from the click until the new pane's terminal shows its prompt, polled every frame |
| Four visible terminals flooding at once, 16 more agents idle, no main-thread task > 50 ms | no long task at 18.6 MB/s together | 4 × 10 MB, drained in 2.1 s (long-task API in headless Chromium) |
| Page memory | 15–19 MB JS heap | 20 agents listed, 4 terminals open |
| One terminal flooding output, no main-thread task > 50 ms | no long task at 8–9 MB/s | 20 MB through `yes \| head -c`, drained in 2.4 s |

The first run measured the echo at 80 ms (p95). Two causes, both in the hub and node, both invisible to unit tests:
the hub's client loop drained terminal frames from nodes only on its 20 ms wake-up instead of when they arrived, and
nobody had set `TCP_NODELAY`, so Nagle's algorithm and the peer's delayed ACK held small frames back for up to 40 ms
whenever keystrokes came less than a round trip apart. The loop now wakes on a terminal frame, and the hub's accepted
sockets and the node's uplink set `TCP_NODELAY`.

Not measured: twenty terminals all open and busy at once (the wall shows four; the other agents' output is not relayed to the browser), and any machine over a real network.

### Many panes in a real browser (M1.3, 2026-11-30)

`node scripts/perf-panes.mjs [MB per pane]` starts six shells on a hub and a node on one machine (debug build, blackview, Linux) and
opens them in headless Chromium (software frames, 1440x900): one, four and six terminal panes on screen (the layout presets), each
pane flooding `yes ... | head -c` at once, while the page counts the time between animation frames and the long main-thread tasks.
Then a key is typed into one pane, first with the other five quiet, then while they flood, and timed until its echo is drawn.

| Scenario (4 MB per pane) | Result | Budget |
| --- | --- | --- |
| idle, six panes | frames p50 16.7 ms, p95 16.8 ms | — |
| one pane flooding | frames p95 16.8 ms, max 16.8 ms, no frame over 33 ms, no long task (6.0–6.5 MB/s) | no task > 50 ms |
| four panes flooding | frames p95 16.8 ms, max 33.3 ms, 0–1 of ~100 frames over 33 ms, no long task (8–10 MB/s together) | no task > 50 ms |
| six panes flooding | frames p95 16.8 ms, p99 33.4 ms, max 33.4–50.0 ms, 2–3 of ~140 frames over 33 ms, no long task (~10 MB/s together) | no task > 50 ms |
| key → echo drawn, the other five quiet | p50 18–19 ms, p95 35.5 ms, max 36.5 ms (60 keys; headless frame pacing adds up to a frame) | p95 ≤ 16 ms + pacing |
| key → echo drawn, while the other five flood **in the same window** | p50 35 ms, **p95 358–411 ms, max 455–662 ms** (3 runs) | **missed** |
| key → echo drawn, five panes of the same window flooding, **window credits** (ADR-0139, the terminal pays once xterm took the bytes) | p50 65 ms, **p95 94 ms**, max 116 ms | still over |
| page JS heap, six panes after ~244 MB drawn | 37–75 MB | — |

Drawing holds up: six panes flooding at once keep the frame clock at 60 Hz with no long task. **Input does not outrank output when
one window shows several busy terminals:** the echo of the pane being typed in waits behind the other panes' output. Where it waits,
from one-off experiments on the same build (stock code unless said):

- not the window's main thread: no long task, frames on time throughout;
- not the node: with the five floods running but not shown in any window (background tabs), the echo stays at p95 53 ms;
- per window: with the typed pane alone in one window and the five floods drawn by a second browser process, the echo stays at p95 38 ms (2 runs, max 54 ms);
- shrinking the node's shared relay queue (256 frames) to 8 changes nothing (p95 513 ms); shrinking the hub's per-window relay queue
  (`router.rs` `RELAY_QUEUE`, 512 frames of up to 16 KiB, one FIFO for all of a window's terminals) to 32 halves it (p95 178 ms, and the
  floods slow down because their relays overflow and resubscribe). The rest waits further on: the WebSocket writer, the TCP send buffer
  and the browser's receive side, all FIFO across a window's terminals.

Built since: the hub's per-window queue is fair per terminal (d30f9093) and a window pays for what it has read (ADR-0139, window
credits). Paying when a frame arrives brought the echo only to p95 300 ms: the backlog moved into the terminals' own write buffers. The
web window therefore pays for a terminal's output once xterm has taken it; with that the echo is p95 94 ms in the browser (loopback
bench with a window reading 10 MB/s: 27 ms). What is left is tracked in [follow-ups](../backlog/follow-ups.md) ("Input behind other
panes' output").

**Where the rest waits (t-562, 2026-12-01, blackview, debug build of main at 9c050fc9, headless Chromium, 4 MB per pane, 60 keys per
run).** On this build the echo with five panes of the same window flooding is p50 42–44 ms, p95 56–59 ms (2 runs); the other five quiet,
p50 18.5 ms, p95 36 ms (headless frame pacing).

| Experiment (one change each, temporary) | key → echo while five flood | Six panes flooding |
| --- | --- | --- |
| stock (`RELAY_BUDGET` 256 KiB) | p50 42–44 ms, p95 56–59 ms | 13.3–13.6 MB/s |
| the five floods' output not parsed at all (written frames over 512 bytes paid at once and dropped) | p50 37–46 ms, p95 52–73 ms | — |
| `RELAY_BUDGET` 128 KiB | p50 36–39 ms, p95 49–51 ms | 13.7–14.0 MB/s |
| `RELAY_BUDGET` 64 KiB | p50 35 ms, p95 49 ms | 13.2–14.9 MB/s |

A CPU profile of the page while the echo is timed (5.6 s sampled, an unminified build): xterm's parsing and DOM rows 46 %, the browser's
own work (style, layout, paint) 38 %, idle 6 %, the window's frame decoding and credits under 2 %. So the page's one thread is nearly
full while five panes flood, yet **the five panes' xterm work is not what the echo waits for**: with their output not parsed at all,
the echo is the same. A per-frame write budget shared across terminals would therefore not help, and is not built. A smaller window
budget takes about 7 ms off (64 KiB is no better than 128 KiB) and keeps throughput on this machine; over a slower link it would cap a
window at about budget ÷ round trip (128 KiB over 50 ms is 2.6 MB/s), so it is left at 256 KiB until the budget follows the measured
round trip (ADR-0139's open question 1). What remains, p95 about 50–59 ms, is what the echo took earlier with the five floods running
but drawn by no window at all (p95 53 ms, above): it lies on the node and hub path under load.

**One key's way, timed at each point (t-567, the same day).** `PERF_SPLIT=<file>` makes `perf-panes.mjs` log every frame the page sends
and gets (wall clock, stream, size) and, per key, when its `terminalInput` left, when the pane's echo frame came back, when the row
changed, and when the command's answer came back; the hub and the node ran under `strace -f -tt -yy --seccomp-bpf` (one of them at a
time, so the other runs at full speed) for the points in between. Two findings change the picture above:

- **The ~50 ms is mostly the debug build.** With a release build (`AGORA_PERF_BIN`, `perf-panes.mjs 16` so that the floods, at 58 MB/s
  together, still run while the keys are typed): quiet, key → echo drawn p50 3.7–4.1 ms (the echo is back on the wire in 1.2 ms);
  while five flood, p50 24–31 ms, p95 60–83 ms (5 runs). In the debug build the hub and node turn the key around slowly under load
  (hub-only trace: hub in → hub to node p95 7.4 ms, and the node and the hub's return leg p50 8.9 ms, p95 46.6 ms).
- **In the release build two parts are left, and neither is a queue on the page.** The echo is back on the wire in p50 1.2–2.8 ms, with
  p95 spikes of 18–37 ms that delay the command's answer just as much (so they are on the key's way in, shared by both); and the page
  draws the echo a frame later than when quiet (back → drawn p50 ~20 ms against 2.3 ms), even with the five floods' output not parsed,
  when a CPU profile shows the page's thread 62 % idle: a missed frame, not a backlog.

Ruled out with release or debug builds, each by two or three runs: the node's uplink reading the hub's socket before anything else
(`biased` select; release p95 27–37 ms on the wire, unchanged) and the node's relay channel of 8 frames instead of 256 (debug, unchanged).
In a hub-only trace of the release build the slow keys (on the wire over 10 ms) wait in the hub between reading the key from the window
and writing it to the node (p50 5.9 ms, p95 39 ms) and between the echo leaving the hub and reaching the page (p50 11.8 ms, p95 36 ms);
strace's own cost and TLS (records are matched by size) make those two figures approximate.

**What holds it: the CPU.** A capped drain in the hub's window loop (at most 32 KiB of relayed frames per pass, then read the
window first) did not change it either (release, 3 runs, wire p95 28–34 ms). Summing `/proc/<pid>/task/*/schedstat` every half second during a stock
release run: while five panes flood, the node's threads together run 4.1 CPU-seconds a second and wait in the run queue another 4.5,
and the hub's run 0.1 and wait 0.16–0.20; `/proc/pressure/cpu` ("some") grows by about 55 % of wall time. When the floods end both
waits fall to 0. On this 12-thread machine the floods' own processes, the node moving them (the five floods of the echo step write
about 140 MB/s together: 800 MB in 4.7–5.7 s) and Chromium take every CPU, and the hub and the node wait to be scheduled before they
read a key or pass an echo on. It is not a queue in Agora, which is why none of the queue changes above helped.
Per thread (`/proc/<pid>/task/*/stat` while the keys were typed, release): the node's `agora-terminal` threads (one per terminal, its
own emulator) about 75 % of its CPU, the pseudo-terminal readers about 23 %, the uplink 3 %; the hub 55 ms/s in all. Two more
experiments did not help: the agents' shells at `nice -n 10` (wire p95 22–30 ms: the floods' own processes are not the main cost) and
every `agora-terminal` and reader thread of the node at nice 10 (p95 41–45 ms; that also slows the typed pane's own thread, which the
echo passes through). What would: less CPU per byte in the node's emulator threads, or a lower priority for the threads of the
terminals nobody is typing in.

**Today's single-machine stress limit (recorded 2026-12-01, t-567).** With the browser, the hub, the node and five panes flooding as fast
as `yes | head` writes, all on one 12-thread machine (blackview, release build), a key typed into a sixth pane of the same window shows in
p50 24–31 ms, p95 60–83 ms (quiet: p50 3.7–4.1 ms, p95 35 ms). The machine is out of CPU meanwhile (the node about 4 CPU-seconds a
second while the five floods write about 140 MB/s, `/proc/pressure/cpu` "some" about 55 %), so this is the limit of this setup, not of the design: ADR-0022's p95 ≤ 16 ms
input budget is not met while five terminals flood at full speed on the same machine as the browser.

**The node's CPU per byte (t-569, the same day).** Over a whole release `perf-panes.mjs 16` run (976 MB through six terminals) the node
used 27.1 CPU-seconds, **27.8 ms per MB** (36 MB/s per CPU), and the hub 2.2 ms per MB. (An earlier figure here, about 70 ms per MB,
divided the node's CPU during the echo step by the 58 MB/s of the six-pane step instead of the echo step's ~140 MB/s; it was wrong.)
`agora-bench` now runs the node's own terminal path too (`node-terminal-throughput`, `node-terminals-6`: the flood through
`agora_node::terminal::TerminalHandle`, its actor, the node's scrollback and one subscriber reading everything, as one window's relay):
on blackview, 5 s each, one terminal 85.1 MB/s against 89.8 for the bare emulator (`pty-vt-throughput`), six terminals 209 against 231
for twenty bare ones. With the perf-panes content (`yes` of 64 characters in a 70×20 terminal) the bare emulator with its reader takes
about 16 ms of CPU per MB and the node's terminal path about 21: the node adds about 30 % around the emulator, and the relay, the local
socket and the uplink another 7 ms or so. So the machine runs out of CPU because five floods at full speed write ~140 MB/s, not because
the node is wasteful per byte; cutting what it adds could give back about a third of its CPU, not the several times the wrong figure
suggested.

**What trimming it gave (t-569, nothing kept).** Per thread over a whole run (release, perf-panes 16): the node's `agora-terminal` actors
19.8 ms per MB, the pseudo-terminal readers 5.7, everything else about 3 (uplink 1.4, supervisor 0.7, relay and control under 1). Under
a flood the pseudo-terminal is read in small pieces (456 bytes on average for `yes` on Linux, 2,000 and more pieces per MB), and the
per-piece costs were the candidate: one lock, one wake-up and one broadcast each. Taking what already waits behind a piece (up to the
reader's 16 KiB, so a lone echo is not held) gave in `agora-bench` 85 → 94 MB/s and 29.6 → 27.0 ms per MB for one terminal, 208 → 214
MB/s for six; in the real path it did not: the node 27.3–27.8 ms per MB before, 28.1–28.4 after (3 runs each), the six-pane flood
59.3–59.6 MB/s before, 53.8–54.3 after (the larger frames do worse further on), the echo while five flood p95 66 against 60–69 ms. It is
not kept. The copy of each piece for subscribers is about a microsecond per 16 KiB and the relay's local-socket hop under 1 ms per MB:
not worth a change either. The bench's own per-MB cost rises from 17 ms with one terminal to 26 with six (this machine is 6 cores with
two threads each), which is what the node shows in the real run: the node's path is the emulator's cost under parallel load, about 10 %
over the bare emulator.

**Where the node's terminal path's extra goes (t-4633, 2026-12-09, nothing to cut).** `agora-bench run --threads` now prints each terminal
scenario's CPU per MB by thread (Linux, from `/proc/self/task/*/schedstat`, over the same window as the bytes). Method: `taskset` to four
separate physical cores, the variants run in turn for five rounds, medians, and a subscriber that waits (parks) for each piece against one
that spins; the feeding harness was temporary and is not kept, while `--threads` on `node-terminal-throughput` shows the parked-subscriber
split on any Linux machine. With the perf-panes content fed through the node's real `TerminalHandle` as recorded `yes` lines in 456-byte
pieces (a wrapped pseudo-terminal, no reader thread or `yes` process; four separate cores; five interleaved rounds; medians, ms of CPU per
MB, blackview, release): the bare emulator 12.6; the node's actor with no subscriber 12.8, and with its per-piece `Arc` copy made and
dropped 12.6, so the lock, the clock reads and the copy cost nothing measurable; with one subscriber that waits for each piece, the actor
15.2 and the subscriber 8.6; with a subscriber that never waits (spins), the actor 12.7–13.0. So the whole gap of `node-terminal-throughput`
over `pty-vt-throughput` is waking a subscriber that is parked after every piece: the bench's own reader, which only counts bytes. The real
node does not pay it: over a whole `perf-panes.mjs 16` (976 MB through six terminals, release, sampled each second by thread) the
`agora-terminal` actors used 19.5 ms per MB and waited voluntarily only about 24 times per MB, the pseudo-terminal readers 6.2 ms (about 270
waits per MB), the uplink that carries the window's subscription 0.9 ms and the control pumps (`agora-control-term`) 27 ms in all: their
consumers run behind, so a piece finds them busy, not parked. The actors' 19.5 against the bare emulator's 12.6 is the emulator under six
terminals' parallel load on 6 cores with two threads each (in the bench with six terminals at once, not pinned, the bare emulator took 22–24
ms per MB and the node's actors 22–25), not the node's own work. Neither candidate on the pump changed anything in the bench (encoding the
frame from the shared piece instead of copying it first, 11.1 against 11.0 ms per MB; writing every frame already queued in one write,
10.5–11.1), and the echo while five flood stays where it was (perf-panes 16 on this build: p50 25.9, p95 74.8 ms). Nothing was changed.

**Why not lower the priority of the terminals nobody types in (option b).** On Linux an unprivileged process can raise a thread's nice
value but not lower it again unless `RLIMIT_NICE` allows it (`ulimit -e` is 0 here, the default on most distributions), and leaving
`SCHED_IDLE` needs the same; a pane lowered while quiet would stay slow once its person starts typing in it, the one that matters.
`SCHED_BATCH` can be left but does little, and the nice-10 run above showed the typed pane's own thread suffering. Windows and macOS can
lower and restore; Linux, where it matters most here, cannot.

**Holding the other terminals back while a person types (t-3175, 2026-12-06).** The one lever left on the node is to make the other
terminals produce less while a person types: a terminal's actor that stops reading backs up its pseudo-terminal, so the program
itself slows. Temporary variants, a release build of eb77a09ed on blackview, `perf-panes.mjs 16`, interleaved, nothing else building;
key → echo drawn while five flood, p50/p95 ms (quiet: p50 3.3, p95 19–35):

- stock 31/69–81 (3 runs), the floods at 173–185 MB/s;
- the node holding the others until the echo is out (cap 50 ms) 29–34/71–83, and the page holding the other panes' writes until the
  echo is drawn (cap 50 ms) 30–35/65–82: no change;
- the node pausing the others for 250 ms after each key 19.8–19.9/20.0–20.2: the budget's level, but the floods deliver nothing while a
  person types (one key about every 60 ms re-arms the pause, as any typing faster than four keys a second would);
- a throttle (the others sleep as long as they work in the 250 ms after a key) 42–46/57–60 at 73–79 MB/s, holding until the echo is
  out plus 35 ms (cap 100) 35/56 at 90–91 MB/s: about half the rate, a better p95, a worse p50, the budget missed;
- at a usual rate (each flood about 2 MB/s, 10–11 MB/s together, CPU "some" about 5 %) stock is 41–51/66–72 and the time is the page's
  drawing (back → drawn p50 30–36, p95 57–69); only the pause helps (19.8/33.7), the page holding writes gives 33–38/62.

Rates count the floods' bytes from the first key to the last flood's end, typing in batches of 20 keys, so they are approximate to
about 1.3 s. The stock, both holds and the pause figures above come from a clean series; the throttle, the hold plus 35 ms and the
usual-rate figures ran while another agent's end-to-end test (a scratch hub, three nodes, a second headless Chromium) shared the
machine, so they are indicative until rerun on a quiet one. Only stopping the other terminals meets the budget, and that stops programs that may be someone else's; whether the node
may do that was [ADR-0159](../adr/0159-a-typed-terminal-may-hold-back-the-others.md), rejected on 2026-12-06 (option (c), no node
policy); the client-side step follows (t-3204).

**The same in Chrome with the GPU, on the Mac, and drawing the other terminals less often (t-3204, 2026-12-06).** Setup: mac (Apple
M4, MacBook Air with a 60 Hz built-in display, AC power), a release build of `470405c12`, Chrome 158 in a window on the screen
(`PERF_HEADED=1`: GPU compositing at the display's rate, no background throttling), `perf-panes.mjs 16` with `PERF_SPLIT`, the
terminals drawn by the page (DOM, the default). Key → echo drawn, p50/p95 ms, three runs:

- quiet: 15–21/33–40, back → drawn 13–19/31–38, out → back 1.4/2–5;
- five flooding (all still flooding at the end): 34–39/71–81, back → drawn 32–34/67–71, out → back 1.0–1.2/18–24. The node and the
  wire take about 1 ms at the median. The rest is the page.

The frame clock here gives 16.7 ms at the median and 33.4 at p95 even with nothing to draw (idle, 6 panes). An echo is measured to
the frame after its row changed, so p95 ≤ 16 ms cannot be met on a 60 Hz display even when quiet. Headless Chrome on this Mac is
no reference: its frames come every 33–67 ms when idle, and echoes take 105–122/178–247.

Drawing the other terminals less often while one is typed in (a temporary page change, not kept): their output was gathered and
written at most every N ms while another terminal had had a key in the last second, and paid for (ADR-0139) only once written. Five
flooding, p50/p95, with the same build:

- gathered every 100 ms 37/115, every 250 ms 34/262 (stock in the same series 34/66 and 38/71). The gathered piece is one large write,
  and the echo's frame waits behind it (out → back p95 86 and 233);
- gathered every 100 ms with at most 64 KB a terminal each time 33/99; 16 KB (about 160 KB/s a terminal, a heavy throttle) 33/67.

None of them helps. Back → drawn stays at 32 at the median whatever the others do, and gathering only makes the page's work lumpier.
A lower draw rate for the terminals not being typed in is therefore not proposed. Left open: the graphics-card renderer
(Settings → Terminal, `gpu`), which `perf-panes.mjs` cannot measure, because it reads the rows from the page's text and a WebGL
terminal has none; and Chromium with the GPU on blackview.

**On Windows at 125 % and 150 % (2026-12-01, mesh task t-393).** The same script on WHITE (Windows 11 Pro 10.0.26300, Ryzen 9 9950X3D,
32 logical CPUs), a debug build of `main` at baf8f362 (window credits on), headless Chromium 1248 (Playwright 1.64), 1440x900 CSS
pixels at a device scale factor of 1.25 and 1.5 (`PERF_SCALE`). Other agents ran on the machine meanwhile (38–59 % CPU). The Shell
there is MSYS `sh`, and its `yes | head` writes to the pseudoconsole at only 0.6 MB/s even with no window showing the terminal
(`cat` of a file 8 MB/s, a pipe with no terminal 28 MB/s, `cmd /c type` 1.1 MB/s; the same with a release build), so on Windows the
script floods with `cat` of a file of the same lines; with `yes | head` every row timed `head`, at 0.1–0.4 MB/s.

| Scenario (4 MB per pane) | 125 % (2 runs) | 150 % (1 run) |
| --- | --- | --- |
| idle, six panes | frames p50 16.7 ms, p95 16.8 ms | the same |
| one pane flooding | frames p95 16.8 ms, one frame of 190–230 ms, no long task (5.9–6.4 MB/s) | frames p95 16.8 ms, max 63 ms, no long task (7.8 MB/s) |
| four panes flooding | frames **p95 456 ms**, 5–6 of ~56 frames over 33 ms, 4–5 long tasks of up to 490 ms (5.6 MB/s together) | p95 407 ms, 5 of 62 over 33 ms, 2 long tasks of up to 484 ms (5.5 MB/s) |
| six panes flooding | frames **p95 431–467 ms**, 7–8 of 75–85 frames over 33 ms, 7–8 long tasks of up to 497 ms (5.3–5.8 MB/s) | p95 467 ms, 10 of 89 over 33 ms, 6 long tasks of up to 489 ms (4.6 MB/s) |
| key → echo drawn, the other five quiet | p50 36 ms, p95 36.6–36.7 ms, max 54–86 ms | p50 36 ms, p95 36.5 ms, max 41 ms |
| key → echo drawn, five panes of the same window flooding (window credits) | p50 71–535 ms, **p95 1.09–1.22 s**, max 1.73 s | p50 86 ms, **p95 1.22 s**, max 1.79 s |
| page JS heap, six panes after ~244 MB drawn | 37–79 MB | 101 MB |

Throughput matches Linux, and the scale changes little. What differs from Linux is a handful of main-thread stalls of 400–500 ms
while four or more panes flood, which also hold the echo. They land on whatever runs at the time (a CPU profile and a timeline trace
of the six-pane flood): a minor GC whose parallel phase took 460 ms, a paint, a layerize, a mouse event, an animation-frame callback,
a text-shaping layout, and small xterm functions charged hundreds of milliseconds of self time (`_syncTextArea`, `setScrollPosition`).
The machine itself was not starving threads: a busy loop in Node during the 150 % run saw no gap over 48 ms. Turning off Chromium's
EcoQoS for background processes changed nothing. They are WHITE's own CPU cap, not the browser's (traced 2026-12-11, "A
timeline trace" below). The quiet echo's constant 36 ms (18–19 ms on Linux) is most likely the measurement's phase lock described
under "Through a hub on another machine" below, not a frame Windows adds.

**The same in a headed Edge (2026-12-01, mesh task t-512).** Microsoft Edge 158, headed on WHITE's display (100 % scaling, 60 Hz), the page
at a device scale factor of 1.25 and 1.5, a debug build of `main` at c5c38948. The stalls are the same, so they are not an artefact of
headless Chromium; headless Chromium on Windows drew with the GPU too (WebGL reports ANGLE on Direct3D 11), so "software frames" in the
script's first line holds on Linux only.

| Scenario (4 MB per pane), headed Edge | 125 % | 150 % |
| --- | --- | --- |
| idle, six panes | frames p50 16.7 ms, p95 16.8 ms | the same |
| one pane flooding | frames p95 16.8 ms, max 94 ms, no long task (7.6 MB/s) | frames p95 33.3 ms, max 316 ms, no long task (5.2 MB/s) |
| four panes flooding | frames p95 468 ms, 4 of 57 over 33 ms, 2 long tasks of up to 472 ms (6.6 MB/s) | p95 447 ms, 5 of 56, 3 long tasks of up to 498 ms (5.6 MB/s) |
| six panes flooding | frames p95 412 ms, 7 of 87 over 33 ms, 6 long tasks of up to 494 ms (5.7 MB/s) | p95 443 ms, 7 of 91, 4 long tasks of up to 492 ms (5.9 MB/s) |
| key → echo drawn, the other five quiet | p50 36 ms, p95 36.6 ms | p50 36 ms, p95 36.6 ms |
| key → echo drawn, five panes of the same window flooding | p50 46 ms, **p95 1.23 s**, max 1.81 s (59 of 60 within 2 s) | p50 36 ms, **p95 1.77 s**, max 1.83 s (57 of 60) |

**Headed Chrome with the GPU, a release build, and what the stalls are not (t-3204's Windows half, 2026-12-06, white/agent-85).**
Setup: WHITE (Ryzen 9 9950X3D, 16 cores in two CCDs, 32 logical CPUs, RTX 5080, 60 Hz display at 100 %, the High performance plan,
AMD's 3D V-Cache service running), a release build of `85f396f0b`, Chrome 158 headed with the GPU (`PERF_HEADED=1`),
`perf-panes.mjs 16` with `PERF_SPLIT`. The person's own programs kept the machine at 39 % CPU on average (28–53 %) with nothing of
this run going. Each run was started outside every job, with its priority class chosen; eight runs, interleaved.

| Run | 4 panes flooding: frames p95, long tasks (longest) | 6 panes flooding | echo, five flooding: p50 / p95 |
| --- | --- | --- | --- |
| Normal (3 runs) | 420–450 ms, 10–14 (457–837 ms) | 466–478 ms, 16–17 (488–1061 ms) | 52–56 / 516–629 ms |
| BelowNormal (3 runs) | 383–454 ms, 9–13 (440–462 ms) | 448–473 ms, 17–18 (488–599 ms) | 48–70 / 514–1080 ms |
| Normal, pinned to CPUs 0–15 / 16–31 (one CCD each) | 433 / 405 ms, 10 / 10 | 455 / 453 ms, 13 / 17 | 47 / 689, 61 / 1082 ms |

Quiet, the echo is p50 36 ms, p95 36.4–37.1 ms in every run: the key reaches the node and its echo comes back in p50 10 ms
(most likely ConPTY's and MSYS `sh`'s timer tick, as the table under "Measured on macOS and Windows" says), and back → drawn is
24 ms (frame pacing at 60 Hz). While five panes flood, 14–24 of the 60 keys hit a stall (key → drawn over 150 ms). The other keys echo in p50
45 ms, p95 78–104 ms, with back → drawn p50 33–38 ms: one frame more than quiet, the shape the Mac shows. Every stall shows on
every leg at once (out → back, back → drawn and the command's answer all reach 450–600 ms at p95), so it is the page's thread that
stops, not a queue on one leg. A stall lasts about 450 ms whether four or six panes flood (now and then about twice that); more panes
give more of them, and one pane gives none to two.

What the stalls are not:

- **The node's priority.** WHITE's logon task starts the node at Task Scheduler's priority 7: BelowNormal, with low memory and I/O
  priority, which every agent and browser under it inherits (2026-12-02). Normal and BelowNormal runs are alike, and so is a run
  started through WMI, outside that tree altogether (Normal, memory priority 5): frames p95 433/469 ms, echo p95 510 ms. The logon
  task keeps its priority.
- **The two CCDs.** A run with the browser, the node and the floods all pinned to one CCD, either one, stalls the same.
- **EcoQoS.** No Chrome process of a run is throttled (`ProcessPowerThrottling` state 0); the GPU process only lets Windows decide.
- **The machine.** A probe beside a run, at the same priority (Node, two threads waking each other through `Atomics` and a 2 ms
  timer, 9 775 rounds), saw no gap over 50 ms and a longest wake of 2.1 ms while the page stalled again and again.

A timeline trace of 2026-12-02 (`perf-panes` six-pane flood, re-read): each main-thread task over 300 ms has about 450 ms of wall
time and 0–44 ms of thread time, the gap inside trivial work (a paint whose children take 0.3 ms, a mouse hit test, an incremental
marking step). The renderer's thread is not running, not waiting on a lock or a call the trace shows.

**What the stalls are (t-5962, 2026-12-11, white/agent-108).** Not Chromium's, as this section first said. On a release build of
`e8f314abc`, `perf-panes 16` gives the same stalls headless, in a headed Edge 158 and under a trace (frames p95 395–404 ms with four
panes flooding, 435–447 ms with six; the echo while five flood p95 503–527 ms; quiet 36 ms). A context-switch trace of the whole
machine (ETW, recorded as an administrator, during the headed run) shows holds of about 450 ms every ~585 ms that hit every busy
process of the run at the same moment: Edge, the node, `conhost`, `sh`, `cat` and `git`. Each held thread is switched out Ready
(runnable) at the end of its quantum and its CPU then runs the idle thread, while about 20 of the 32 CPUs idle: the shape of a job
CPU-rate hard cap. The run's processes sit in jobs held by a third-party CPU governor service installed on WHITE, which caps busy
processes (the person confirmed it caps CPU); a CPU burner started from a shell outside those jobs, during a flood, saw no gap over
50 ms. So the stalls are WHITE's CPU cap, neither Chromium's nor Agora's; the earlier note that a job CPU-rate cap was ruled
out was wrong. A Windows machine without such a governor is not expected to show them.

#### Typing beside 16 active terminals (t-13459, 2026-12-22)

**Before timing on WHITE, check the test process and its children for a job CPU limit.** Read
`QueryInformationJobObject(NULL, JobObjectCpuRateControlInformation, ...)` from a test process during
the workload as well as before it. If a hard cap is present or the trace shows the simultaneous holds
described above, flag the run and repeat on an independent machine before attributing the tail to Agora.
A single uncapped sample from the parent does not establish that the children ran uncapped.

The argument in `node scripts/perf-panes.mjs 16` is a size in MB. The original echo test has **five**
background terminals. The release comparison used `e88880fa8` with the harness guard from `fd36fdb39`,
a local hub and node in disposable homes and headless Chromium at 1440 × 900. Set `AGORA_PERF_BIN`
to the release executable and `PERF_SPLIT` to a new JSON path per run. Set `PERF_WRITERS=1`, `4` or
`16` to add exactly that many writers beside the echo pane. The writers wait for a common start.
For 16 writers also try `PERF_REDRAW=1` (staggered coloured updates of about 1 KB at up to 10 Hz) and,
separately, `PERF_RATE=1` (up to 1 MB/s per writer).

Each cell gives p50 / p95 / maximum in milliseconds over 60 keys. The clock stops at the animation
frame following the echo's change to the terminal rows. This includes the browser's frame pacing and
the trip through the hub. These measurements do not certify the 16 ms direct-path budget.

| Machine and background workload | Run 1 | Run 2 | Run 3 |
| --- | ---: | ---: | ---: |
| blackview, 16 quiet | 36 / 40 / 54 | 36 / 43 / 46 | 36 / 42 / 125 |
| blackview, 1 flood | 20 / 46 / 66 | 20 / 45 / 59 | 20 / 51 / 67 |
| blackview, 4 floods | 44 / 144 / 150 | 40 / 140 / 149 | 42 / 123 / 139 |
| blackview, 16 floods | 372 / 648 / 928 | 391 / 628 / 727 | 370 / 648 / 748 |
| blackview, 16 redraws | 76 / 86 / 99 | 80 / 94 / 121 | 75 / 85 / 97 |
| blackview, 16 rate limited | 109 / 140 / 158 | 105 / 144 / 187 | 105 / 138 / 176 |
| WHITE, 1 flood | 37 / 253 / 254 | 37 / 211 / 243 | 37 / 263 / 272 |
| WHITE, 4 floods | 44 / 492 / 1085 | 48 / 509 / 649 | 46 / 488 / 506 |
| WHITE, 16 quiet before each flood | 36 / 40 / 52 | 36 / 40 / 58 | 45 / 72 / 3441 |
| WHITE, 16 floods, CPU governor | 1203 / 2335 / 2381 | 582 / 1229 / 1706 | 1130 / 1736 / 1770 |
| WHITE, 16 redraws | 36 / 55 / 64 | 36 / 52 / 52 | 36 / 53 / 525 |
| WHITE, 16 rate limited | 83 / 382 / 976 | 77 / 425 / 681 | 86 / 907 / 964 |

**Independent Linux check on gmktec, 2026-12-23.** One run per mode on 16 logical processors
with the same release build revision and script, headless Chromium build 1255 and the DOM renderer.
Another project's Go test ran at the start. The one-minute load average before the flood was 11.4,
including part of the build. These runs show a range under those conditions. They do not rank the
machines. Each row recorded all 60 keys within two seconds both before and during the workload.
All 16 writers were still active at the end.

| 16 writers | Quiet p50 / p95 / max (ms) | Busy p50 / p95 / max (ms) | Median key to send / send to return / return to frame (ms) |
| --- | ---: | ---: | ---: |
| Continuous | 36.0 / 40.8 / 84.0 | 290.8 / 429.5 / 614.4 | 0.3 / 185.6 / 98.7 |
| Staggered redraws | 36.3 / 42.7 / 51.4 | 83.9 / 116.4 / 121.2 | 0.2 / 53.6 / 32.1 |
| Up to 1 MB/s each | 35.6 / 48.1 / 53.0 | 105.5 / 171.5 / 208.3 | 0.2 / 51.9 / 52.9 |

Across the Linux samples the busy p95 ranged from 429.5 to 648 ms for continuous writers,
85 to 116.4 ms for redraws and 138 to 171.5 ms at up to 1 MB/s each. On gmktec the median
time from sending the command to its acknowledgement was 18.1, 52.7 and 41.9 ms respectively.
For continuous output, Chromium, hub, node and writers used 89%, 9%, 474% and 380% of one core.
For redraws they used 153%, 3%, 6% and 3%. The page does substantial work even in the redraw case.

On blackview, agent-304 repeated the first single-writer run (80 / 317 / 405) after overlapping load.
The writer had used 16% of one core there and about 99% in the three runs shown. With 16 floods on
that 12-thread host, the node, writers, hub and Chromium used about 447%, 326%, 8% and 68% of one
core respectively. With 16 redraws they used 4%, 3%, 2% and 139%. Browser CPU counts processes
present at both samples. Children started between samples are excluded.

**WHITE's heavy runs measure the governor as well as the application.** A separate probe in a child
of the test runner reported flags 5 and a rate of 625 (6.25%, equivalent to two of the 32 logical
processors). Another sample showed no cap. We did not change it. With 16 ASCII writers a renderer
task lasted 1137 ms with 25 ms of thread CPU. During another style pass, trace events across the
browser stopped together for 543 ms. A separate 20 ms timer in the first trace never took more than
27 ms. Hiding only the writers while keeping their geometry still gave p95 1760 ms. Requesting WebGL
gave 16 canvases for 17 panes and p95 1130 and 1156 ms under different host loads. A Consolas CSS
override still showed a 1143 ms style pass with 28 ms of thread CPU. None of these comparisons
isolates a rendering improvement. Even the third redraw run had a 525 ms outlier. The first two had
no echo over 64 ms and a separate redraw trace recorded no long task.

For the 16-writer Windows floods we kept the completion marker visible until the page saw it and
extended the observation window from two to ten seconds. Four, zero and zero keys respectively took
more than two seconds. We excluded attempts with a writer watchdog expiry, a marker scrolled away
by the prompt and a key timeout. In the last run the initial stream ID changed or was misidentified.
Its 60 end-to-end times are present but its wire split is unusable. The quiet sample just before it
already had one key over three seconds. A separate repeat between the first and second runs recorded
49 / 113 / 676 ms quiet and 1131 / 1739 / 2243 ms under load, with 59 of 60 keys shown within two
seconds under load. All 60 keys in each half of this repeat had complete timing data.

**One key through the stack.** A separate Windows diagnostic build timestamped the synthetic input
and its return without changing protocol frames. Each column gives p50 / p95 in ms. The flood column
has 57 complete paths out of 60. Each leg has its own distribution, so the columns cannot be summed.

| Leg | 16 redraws | 16 floods, governor present on WHITE |
| --- | ---: | ---: |
| Browser sends → hub receives | 0.5 / 0.7 | 0.6 / 6.3 |
| Hub forwards | 0.3 / 0.6 | 0.6 / 3.9 |
| Hub sends → node receives | 0.1 / 0.2 | 0.1 / 0.4 |
| Node receives → local command | 0.1 / 0.1 | 0.1 / 0.2 |
| Local command → terminal write | 0.0 / 0.0 | 0.0 / 0.1 |
| Terminal write → echoed bytes read | 7.4 / 17.4 | 10.1 / 551.8 |
| Terminal read → local relay | 0.1 / 0.1 | 0.1 / 0.1 |
| Local relay → node sends | 0.1 / 0.1 | 0.1 / 0.2 |
| Node sends → hub receives | 0.1 / 0.2 | 0.1 / 3.8 |
| Hub receives → forwards to browser | 0.0 / 0.1 | 512.8 / 600.6 |
| Hub sends → browser message event | 0.2 / 17.7 | 579.6 / 626.6 |
| Message event → estimated paint callback | 8.7 / 17.5 | 5.7 / 536.2 |
| Paint callback → next frame | 18.8 / 25.2 | 548.2 / 1135.3 |

On blackview the median time to send the key was 0.2–0.3 ms. Under 16 floods the browser saw
the first matching frame 218–249 ms after sending and took another 125–133 ms to show the change.
With staggered redraws these were 47–51 ms and 29 ms. The browser timestamps its own message event,
so the first interval includes any delay in delivering events to the page.

The hub serves one frame per waiting stream in turn. All streams in a window share 256 KiB of credit
(ADR-0139). A pane that just received a key has no reserved credit. The page returns credit after
parsing or after the 500 ms fallback. Each xterm instance schedules its own work. Neither a shared
page deadline nor focused-pane priority is in place. The measurements alone do not justify changing
queue limits, discarding output or delaying hidden panes.

**First key after clicking another pane (t-680, Blackview Linux, Chromium, `8ca5586d`).** The test clicked the receiving pane and
sent a real browser key immediately, without a focus wait. A shell in that pane read each line with terminal echo disabled and printed
the exact bytes it received. The other pane printed the same 8 MB burst of repeated lines as `scripts/perf-panes.mjs`. Its terminal
already showed flood output and had not shown the completion marker when the first key was pressed. The quiet control passed in both
runs. All 40 checks during a burst (20 per run) delivered the complete line in the selected pane. This closes the Linux reproduction
follow-up. The original observation was on Windows Edge and WebView2; those browsers were outside these runs.

**The same check on Windows (t-680, WHITE, Edge 158 headed and the desktop app's WebView2 158, a debug build of `4da097c1`).** Three
Git `sh` panes in a 2×2 layout. Two of them loop `cat` of an 8 MB file while the third reads lines with echo off and appends each
line it receives to a file. Each check clicks a flooding pane, then the reading pane, and at once types a line, with no focus wait
(a second set waits 400 ms between the two clicks). Capture-phase listeners logged each event's pane and the focused element.
All 70 checks delivered the whole line: 35 per browser (5 quiet, 20 with no gap, 10 with the 400 ms gap). In every one, `focusin`
on the clicked pane's `xterm-helper-textarea` came before the first `keydown`, which went to that textarea. So t-635's lost first
key (`or i in…`) does not reproduce on this `main`. That run typed a whole command into a shell instead of a line into a reader, and
had the 3D Office open and six fake agents working. This run had neither; the stalls under a flood are the terminals' either way.

### Through a hub on another machine, over a LAN (M3.8 and M7.11 input, 2026-12-01, 0.3.48)

The same `perf-panes.mjs` steps with the hub on another machine (t-472): a throw-away hub on blackview (release build, 0.3.48 and
main), the node and headless Chromium on gmktec-ubuntu (release build, Ubuntu 26.04), joined through `scripts/browser-harness.mjs`'s
remote mode (`AGORA_REMOTE_ORIGIN`, `AGORA_REMOTE_CA`, `AGORA_REMOTE_ENROLL`, `AGORA_REMOTE_LOGIN`). The two machines reach each other
over Tailscale, which takes the direct LAN path (`tailscale ping`: direct, 1 ms; ICMP round trip 1.10–1.13 ms average, at most 1.6 ms).
A key therefore crosses the network twice each way (window → hub → node, and the echo back): about 2.2 ms of round trips. The baseline
is the same machine with hub, node and window all on it (two runs; the machine was loaded, load average up to 8.6).

| 20 MB per pane | Same machine (gmktec, 2 runs) | Hub on blackview, over the LAN (1 run) |
| --- | --- | --- |
| one pane flooding | 28.3–28.6 MB/s | 28.5 MB/s |
| four panes flooding | 57.8–60.7 MB/s together | 64.8 MB/s together |
| six panes flooding | 66.3–74.6 MB/s together | 77.3 MB/s together |
| frames while flooding | p95 16.8 ms, at most 1 frame over 33 ms, no long task | the same |
| key → echo drawn, the other five quiet | p50 3.8–4.3 ms, p95 34.7–35.6 ms | **p50 36.4 ms, p95 36.7 ms**, max 36.7 ms |
| key → echo drawn, five panes flooding (credits) | p50 31–37 ms, p95 61 ms | p50 36.5 ms, p95 68.8 ms, max 97.5 ms |

Throughput through the remote hub matches the same machine: a 1 ms network is not what limits it. **The echo meets the remote budget**
(network round trip + ≤ 5 ms of Agora): timed on the wire, a key's echo is back in the browser about 3.7 ms after the key leaves it.

**Where the time goes (traces, the same day, mirror run: the window on the hub's machine, only the node on gmktec).** The node (strace
of `gmk-mirror`): the key is read from its uplink, written to the pseudo-terminal 0.36 ms later, and the echo frame is back on the
uplink 0.73 ms after the key arrived. The hub (strace on blackview): the key from the window is on its way to the node 0.8 ms after it
arrived, the echo from the node goes to the window 0.5 ms after it arrived, about 3 ms for the whole round with the wire. The browser
(its WebSocket wrapped and timed against the keydown, agent-113): the key frame leaves at 0.3 ms, the echo arrives at about 3.7 ms, and
the row changes at about 20 ms: xterm draws it at the next animation frame. **The ~36 ms above is the measurement, not Agora:**
perf-panes' echo step stops its clock in a `requestAnimationFrame` after the row changed (one more frame), and it types each key 30 ms
after the last echo was drawn, so every key leaves at the same point of the frame clock, about 2 ms before the next frame. An echo back
within ~2 ms (one machine, ~1 ms) is drawn in that frame and timed at about 4 ms; one back a little later (the LAN, ~3.7 ms) misses it,
is drawn a frame later and timed with the extra frame, about 36 ms. The real difference between the two is the 2–3 ms of network. The
same phase lock is the likely reason the Windows rows above read a constant 36 ms on one machine. A measurement that keys at random
points of the frame, or reads the arrival time as above, gives the transport's own figure.

### Through the hub relay on one machine (M3.8, 2026-12-03, release build of `5029403fd`)

`scripts/perf-relay.mjs` (PW_DIR, `AGORA_PERF_BIN=target/release/agora`, `PERF_KEYS=500`, 20 MB): a hub, a node and headless Chromium on
blackview (Linux 7.0), three runs. Every byte of the terminal goes browser → TLS WebSocket → hub → node link → node → PTY and back, so
the gap to the node alone (`agora-bench`, same build) is what the relay and the client add.

| Measure | Through the hub relay (3 runs) | The node alone | Budget |
| --- | --- | --- | --- |
| key → echo frame back in the page (wire) | p50 0.8 ms, p95 1.1 ms, p99 1.2–1.6 ms (one run 2.6 ms; max 13–27 ms, one key in 500) | `footprint` keystroke echo 0.03–0.10 ms | same machine ≤ 16 ms; remote: RTT + ≤ 5 ms of Agora |
| key → screen text grows | p50 1.9 ms, p95 15.6–15.7 ms, p99 18.2–18.8 ms | — | ≤ 16 ms (headless Chromium's software frame pacing is most of it, see "Through a hub on another machine") |
| one pane flooding 20 MB | 28.6–29.8 MB/s drained at the page | `node-terminal-throughput` 75.8 MB/s | no task > 50 ms at 10 MB/s |
| four panes flooding 10 MB each | 34.2–36.0 MB/s together | — | — |
| hub CPU per MB it sends | 23–29 ms (one pane), 28–30 ms (four panes), 35–36 ms (2 or 4 clients of one pane) | — | — |
| hub resident memory | 36 MB with 4 panes and 1 client; 46–48 MB with 4 clients of one pane (about 3 MB a client) | node 51–52 MB | — |

What the hub sends is far less than the program wrote: 1.7 MB for the 20 MB of `yes` in one pane, 6.0–6.6 MB for 40 MB in four, 2.0
MB to two clients and 3.3–4.2 MB to four for 10 MB. A client that does not keep up gets coalesced updates (latest frame wins, "Data
path" below), and headless Chromium drawing xterm.js is that client here; so "MB/s at the page" is how fast the output is drained to a
correct screen, and the hub's own cost is best read per MB it sent: about 30 ms of CPU per MB (both TLS legs and the framing), so one
core relays about 30 MB/s to clients. The relay adds about 1 ms to a key's round trip on one machine (1.1 ms p95 against 0.1 ms for
the node alone), well inside the 5 ms of Agora overhead the remote budget allows.

**Hub on another machine.** The hairpin ADR-0023 is about (window and node together, the hub elsewhere) was measured on 2026-12-01 over
the LAN (above, "Through a hub on another machine"): the echo is back on the wire about 3.7 ms after the key leaves, for a network round
trip of about 1.1 ms each way; blackview to gmktec over Tailscale is 1.44 ms p50, 1.56 ms p95, 1.61 ms p99 today (300 pings, direct).
A key crosses the network twice each way, so the hairpin costs two round trips plus the relay's ~1 ms: **an estimate**, not a
measurement, for a hub farther away is `2 × RTT + ~1 ms`, which stays within the same-machine budget of 16 ms while the round trip to
the hub is under about 7 ms (a hub on the same LAN or in the same city), and passes it beyond (a hub across a WAN, a VPS in another
region: 30 ms of round trip gives about 61 ms).

**M3.8, recommendation: not built for now.** With the hub on the same machine or LAN (blackview today, and the LAN run above) the relay
meets every budget, so the direct path (ADR-0023) would add a second, encrypted data path and its path switch for no gain. It is the
answer once a hub is used across a WAN with window and node together: measure that hairpin first (`browser-harness.mjs`'s remote mode)
and build the direct path if the echo passes 16 ms (follow-ups).

### Terminal fanout and the node's terminal pipeline, many panes and slow windows (t-5867, 2026-12-10)

agent-230's review named the locks on the terminal path: in the hub, a node key allocated per frame, the relays' lock held while a
window's queue lock is taken, and the slow window's victim found by scanning the relays (`router.rs`); in the node, the terminal's lock
held across the emulator's feed and its subscribers, each control subscriber's copy of every chunk, a resize that calls the platform
under that lock, and the startup rule's looks, which read the screen under the supervisor's lock (`terminal.rs`, `control/server.rs`,
`supervisor/config.rs`). Two harnesses measure the keystroke's echo under that load before anything is changed. Both ran on gmktec
(Linux 7.0, release builds, 2 runs each, load 4–9, with other work on the machine).

**Through the hub** (`crates/agora-hub/tests/terminal_fanout.rs`, `--ignored`). A real hub on a runtime of its own with two workers
(the hub's budget machine has 2 vCPU). A fake machine has N terminals; N − 1 of them write 4 KiB frames at 128 KiB/s each on every
window's relay. Every window watches all N and pays with credits, as the web window does. One more window reads at most 256 KiB/s.
Window 0 types into the quiet terminal every 20 ms with `terminal.input`, the routed command a key takes. The machine writes the key
back on every relay of that terminal. Timed: the key leaving window 0 until its echo arrives, at window 0 and at every full-speed
window. 500 keys a row. Loopback without TLS, so this is the hub's own share of a remote key: at most 5 ms.

| Panes × windows | Delivered | Hub CPU | Echo p95 at the typing window | p95 / p99 / max at every window |
| --- | ---: | ---: | ---: | ---: |
| 6 × 1 | 0.7 MB/s | 0.03 core | 0.70–0.71 ms | 0.70 / 0.79–0.85 / 1.1–2.1 ms |
| 4 × 10 + a slow one | 4.1 MB/s | 0.07 core | 0.80–0.84 ms | 0.83–0.88 / 0.94–1.02 / 4.3–4.5 ms |
| 16 × 10 + a slow one | 20.5 MB/s | 0.18 core | 0.86–0.87 ms | 0.84–0.85 / 0.92–0.96 / 9.8–11.8 ms |
| 16 × 25 + a slow one | 51.4 MB/s | 0.40–0.41 core | 0.86–1.48 ms | 0.84–1.45 / 1.17–2.09 / 26.5–38.4 ms |
| 4 × 50 + a slow one | 20.6 MB/s | 0.23 core | 1.31–1.34 ms | 1.37–1.39 / 1.56–1.63 / 16.1–18.5 ms |

No echo was missing, and no full-speed window's relay was let go. The slow window was let go 42 times in each 16-pane row and once in
the others: it subscribes again, as the web window does. **The hub meets the budget in every row, so nothing in `router.rs` is changed.**
A first version of the harness read about 20 ms in every row because its sockets had Nagle's algorithm on. The hub's own accept
(`server/accept.rs`), the node's uplink and browsers all turn it off, and now so does the harness.

**On the node** (`agora-bench pipeline`). A real node on this machine, with its control socket and real shells. A probe shell's key
goes in with `terminal.input` on the control socket and is timed until its echo arrives on a subscription of the same connection,
300 keys a phase. Sixteen other shells each write about 0.5 MB/s of lines in bursts, read by three socket subscribers each. Each
phase adds load to the one before:
- **attach churn:** new connections subscribe to a flooding terminal with a full history until its repaint, then leave;
- **resize churn:** a flooding terminal is resized every 5 ms;
- **agents started and stopped:** two at a time, of a kind with no startup rule;
- **with the startup rule:** instead of those, agents of a kind with `[[ready]]`, `[[typed]]` and `input_box` rules, prompted in their
  startup window.

| Phase | Load | Echo p95 | p99 / max |
| --- | --- | ---: | ---: |
| 1. the probe alone | — | 0.17–0.18 ms | 0.19–0.20 / 0.2–1.2 ms |
| 2. + flooding terminals | 25.6 MB/s read by 48 subscribers | 0.37–0.59 ms | 1.66–1.86 / 2.6–3.1 ms |
| 3. + attach churn | 620–630 attaches/s | 1.01–1.09 ms | 2.2–2.8 / 4.5–5.3 ms |
| 4. + resize churn | 150 resizes/s | 2.09–2.29 ms | 3.6–4.6 / 4.8–8.2 ms |
| 5. + agents started and stopped | 4–5 starts/s | **69–71 ms** | 78–84 / 92–145 ms |
| 6. + the startup rule instead | 2.3 starts/s | **15–35 ms** | 83–147 / 156–159 ms |
| 7. the startup rule alone | 2.1–2.3 starts/s | **29–67 ms** | 78–83 / 141–143 ms |

**The node breaks the 16 ms budget while agents start or stop, and the startup rule is not the cause.** `agent.start` took 139–161 ms
and `agent.stop` 83–88 ms. A start holds the supervisor's lock across the agent's worktree and its spawn (`control/execute.rs`,
`start_with_options`). A stop holds it while it drops the terminal, which kills the process and joins its thread. A key took the
same lock only to find the terminal's input, so a key typed while any agent on the machine started or stopped waited for it.
Everything else stays far inside the budget: the floods, the attach and resize churn, and the startup rule's own looks.

**The fix: keys and sizes find their terminal without the supervisor.** The node keeps a list from terminal to its input and its size
(`terminal::Terminals`). An agent's terminal is put on it when the supervisor takes the terminal (a start, a restart, a resume, an
adapter taken up, a sign-in), and taken off first when the terminal is dropped, before its process is killed. `terminal.input` and
`terminal.resize` look there and take no other lock than the terminal's own. A key for a stopped agent is refused with
`agent.not_found`, as before. Before and after on gmktec, run in the order before, after, after, before (load 4–6, 6, 10, 18):

| Phase | Echo p95 before | after | max before | after |
| --- | ---: | ---: | ---: | ---: |
| 4. + resize churn | 1.9–7.2 ms | 0.4–3.3 ms | 5.4–19.0 ms | 2.3–9.0 ms |
| 5. + agents started and stopped | **69.7–145.0 ms** | **2.6–9.0 ms** | 157–222 ms | 11.5–25.9 ms |
| 6. + the startup rule instead | 57.1–120.5 ms | 3.2–5.0 ms | 140–274 ms | 19.0–20.7 ms |
| 7. the startup rule alone | 52.5–82.4 ms | 1.3–4.0 ms | 116–148 ms | 12.0–22.0 ms |

The budget is met in every phase. `agent.start` (170–241 ms) and `agent.stop` (83–95 ms) are as slow as before and still hold the
supervisor's lock for every other command; that is a follow-up.

**What a start holds the lock for, and t-5903.** Timing lines in a start, measured on 75 starts in the bench's phase 5, show the lock
held about 75 ms: 3 ms to find the checkout, 42 ms (p90 64) to make the worktree (`git worktree add`) and 28 ms (p90 39) to launch.
A stop's handle drop, which kills and joins, took 0.9 ms (at most 4.5). `agent.stop`'s 80 ms was spent waiting behind the starts.
t-5903 changed two things:
- `terminal.subscribe` finds its terminal through the node's list of terminals, as input does.
- A start runs in three steps. First, under the lock, the checks run and the start takes a place among the node's limits. Then,
  without the lock, it finds the checkout and makes the worktree. Last, under the lock again, it launches the agent. Before the launch
  it checks again what could change meanwhile: the kind is still known, the node is not stopping, and the checkout is not being
  removed. A refused start gives its worktree back after the lock is let go.

On gmktec, the runs went base, + step 2, + step 1, + step 1, + step 2, base (load 6–11):

| Phase 5, agents started and stopped | base | + subscribe from the list | + the worktree without the lock |
| --- | ---: | ---: | ---: |
| Attaches answered during the churn | 233–241/s | 359–382/s | 373–380/s |
| `agent.start`, mean | 141–149 ms | 143–188 ms | 124 ms |
| `agent.stop`, mean | 77–81 ms | 78–87 ms | 68–70 ms |
| Starts | 4.0–4.7/s | 4.0–4.8/s | 5.0/s |

A key's echo stays at a p95 of 2.5–4 ms in every build: keys have not taken the lock since t-5867.

**An adapter's stop without the lock (t-6088 A, 2026-12-11).** An adapter agent's stop used to end the adapter under the supervisor's
lock: its session stop (up to 5 s) and its end with what it started (up to 1 s). Now `Supervisor::stop_detached` takes the adapter (or a
terminal's handle) and its launch's Git file out under the lock, and returns an `Ending` that the command runs once the lock is let go;
a second stop of the same agent finds nothing to end, and the node's shutdown waits for an ending still running (at most 7 s). Measured
on blackview (`adapter_agents::measure_the_supervisors_waits_while_adapters_stop`: 20 fake adapters stopped 5 ms apart while a probe
takes the lock every 2 ms; the old way is `stop`, which runs the ending under the lock; interleaved twice, load 10–19):

| 20 adapter stops | ending under the lock | ending without the lock |
| --- | ---: | ---: |
| Probe's wait, p50 | 0.8–1.0 µs | 0.3–0.4 µs |
| Probe's wait, p90 | 15.0–17.8 ms | 0.7–0.9 µs |
| Probe's wait, p99 | 19.1–21.7 ms | 2.8–2.9 µs |
| Probe's wait, max | 21.5–22.8 ms | 3.5–15.8 µs |
| All 20 stops | 429–467 ms | 414–431 ms |

A fake adapter stops at once; a real one whose session takes seconds to stop held every other command that long before, and holds
none now. The start's spawn and an adapter agent's whole start still run under the lock (t-6088 B).

**A terminal agent's spawn without the lock (t-6088 B1, 2026-12-11).** A start (AgentStart) now judges and prepares its launch under the
lock (`Supervisor::prepare_launch`: every check of a launch, its injected files, its `SpawnPlan`), spawns the process without it
(`LaunchStep::spawn`), and puts the agent in its place under the lock again (`Supervisor::put_back`, which judges again what may have
changed: the node stopping, the checkout being removed, the kind gone; a refused process is ended once the lock is let go). Until the
put-back the agent is in no list, a stop of it answers `agent.not_found`, and its mesh connections and hook reports wait for the put-back
(reports at most 2 s). Measured on blackview (`split_start_tests::measure_the_supervisors_waits_while_terminal_agents_start`: 40 starts
of a `sh` agent, each in its own scope, 5 ms apart, while a probe takes the lock every 2 ms; the old way is `finish_start`, which spawns
under the lock; interleaved, two runs of two rounds, load 3–4):

| 40 terminal starts | spawn under the lock | spawn without the lock |
| --- | ---: | ---: |
| Lock held by a start's last step, p50 | 2.4–2.9 ms | 0.30–0.32 ms |
| Lock held by a start's last step, p90 | 3.3–3.6 ms | 0.33–0.36 ms |
| Spawn without the lock, p50 | — | 2.6–2.7 ms |
| Probe's wait, p90 | 1.5–1.7 ms | 5.2–5.9 µs |
| Probe's wait, p99 | 2.8–3.1 ms | 2.4–2.6 ms |
| Probe's wait, max | 3.9–14.4 ms | 2.7–3.5 ms |
| All 40 starts | 1.17–1.21 s | 1.18–1.20 s |

The probe's p99 left is the start's first step (`prepare_start`), the same both ways. A program slower to spawn, or one started through
the holder, held every other command for its whole spawn before.

**An adapter agent's start without the lock (t-6088 B2, 2026-12-11).** An adapter agent started through AgentStart made its worktree,
spawned its adapter and ran the adapter's handshake (`initialize`, the session's start) all under the lock. It now takes the same steps as
a terminal agent: its worktree is made without the lock (t-5903), its launch is prepared under it (`AdapterPlan`: the account, the
confinement's profile, the shared skills, the logins), and `launch_adapter` runs without it; `put_back` puts the adapter in its place, or
ends it (`discard_adapter`) when the node began to stop meanwhile. Measured as above (`measure_the_supervisors_waits_while_adapter_agents_
start`: 20 starts of the fake adapter, and 4 of one whose session's start answers 2 s late, `--slow-start`, as a real agent's does;
interleaved twice, load 2–4):

| Adapter starts | handshake under the lock | handshake without the lock |
| --- | ---: | ---: |
| Lock held per start, fake adapter, p50 | 2.0–2.3 ms | 0.15–0.16 ms |
| Probe's wait, fake adapter, p90 | 1.4–1.6 ms | 3.4–5.2 µs |
| Lock held per start, slow adapter (2 s), p50 | 2.00 s | 0.18 ms |
| Probe's wait, slow adapter, p99 | 2.00 s | 1.2–1.3 µs |
| Probe's wait, slow adapter, max | 2.00 s | 2.9–3.0 ms |

AgentLaunch, the helpers agents start, resumes and restarts still launch under the lock (t-6088 B3, B1b).

**A resume without the lock (t-6088 B3a, 2026-12-11).** A resume (AgentResume, and the node's own resume at its start) launched the
agent's process under the lock (`resume_in`): an adapter's whole handshake. It now takes a start's steps (`prepare_resume`, the spawn
without the lock, `put_back_resume`); the agent's entry stays listed meanwhile, a second resume of it is refused (`agent.still_running`),
and a stop waits for the put-back (at most 10 s) and then stops it as any running agent. Measured
(`measure_the_supervisors_waits_while_agents_resume`: 4 resumes of an adapter whose session's start answers 2 s late, a probe on the
lock every 2 ms; `resume_in` under the lock against the steps; interleaved twice, load 4–5):

| 4 resumes of a slow adapter | under the lock | without the lock |
| --- | ---: | ---: |
| Lock held per resume, p50 | 2.00 s | 0.19–0.23 ms |
| Probe's wait, max | 2.00 s | 0.11–0.16 ms |

AgentLaunch, the helpers agents start and a tick's restart after a crash still launch under the lock (t-6088 B3b, B1b).

**A restart after a crash without the lock (t-6088 B3b, 2026-12-11).** The supervision tick restarted a crashed agent under the lock, an
adapter's whole handshake included, so every other command and the tick itself waited for it. The tick now plans the restart
(`restart`, `restart_adapter`), and the node's supervision loop starts its process with the lock let go and puts it back
(`put_back_restart`); a `tick` of its own (the tests) still does all of it at once. Measured (`measure_the_lock_held_by_a_restart`: 4
restarts of an adapter whose session's start answers 2 s late, in the tick against left to the loop; interleaved twice, load 2–4): the
lock held per restart went from 2.00 s to 0.52–0.64 ms. AgentLaunch and the helpers agents start still launch under the lock (t-6088
B1b, only if numbers call for it: a terminal agent's spawn holds it about 3 ms).

**An adapter agent's AgentLaunch without the lock (t-6088 B1b, 2026-12-11).** A start in a folder (AgentLaunch, in the folder or a
separate worktree of it) ran an adapter's whole handshake under the lock. Its adapter branch now plans the launch
(`prepare_selected` → `DirectoryStep::Launch`, the held folder moved into the plan), and AgentLaunch starts it with the lock let go and
puts it back; a separate worktree is given back with a launch refused at its put-back. A terminal agent's AgentLaunch is still started
whole under the lock (its spawn, about 3 ms). Measured (`measure_the_lock_held_by_a_folder_launch`: 4 launches of an adapter whose
session's start answers 2 s late; interleaved twice, load 6–12): the lock held per launch went from 2.01 s to 3.1–3.4 ms, the rest being
the checkout's `git` lookup. The helpers agents start (`spawn.rs`) still launch under the lock, an adapter helper's handshake included
(t-6088 B1c: its put-back must judge again that the parent runs and the grant holds).

**An adapter helper's start without the lock (t-6088 B1c, 2026-12-11).** A helper an agent starts (`spawn.rs`) ran its adapter's
handshake under the lock. It now takes AgentLaunch's steps: the helper is recorded as starting under the lock that prepared it (a parent's
stop finds it, `running_helpers`, and waits for its put-back), its adapter starts without the lock, and its put-back judges again that the
node is not stopping, its parent still runs and its start grant is still the one in force (the grants' lock held from that check until the
helper is marked as the grant's); a refusal ends its adapter. Through a 2 s handshake the lock is taken in under 500 ms
(`agent_spawn::a_helpers_adapter_starts_without_the_lock_and_ends_when_its_parent_stopped_meanwhile`), where it was held 2 s; that test
also closes a window older than t-6088: a parent stopped while its helper started left that helper running under nothing.

**A separate worktree's AgentLaunch makes its worktree without the lock (t-10623, 2026-12-18).** A terminal agent's AgentLaunch still
spawns under the lock (t-6088 B1b), about 3 ms; measured, the larger part of a launch in a separate worktree was its `git worktree add`,
made under the lock in `prepare_selected`, for an adapter agent's and a helper's launch too. It now takes a start's way (t-5903):
`prepare_selected` judges the launch and returns `DirectoryStep::Worktree` (with what the start took for itself under the lock: its
prompt, its account, a reused id; a separate worktree never takes a picked conversation), the caller makes the worktree with the lock
let go, and `continue_selected` judges again what may have changed (the node stopping, the checkout being removed, the kind gone, the
selected folder moved) before the start goes on as in the folder; a refusal gives the worktree back. A helper's start also judges again
that its node is not stopping and its asker still runs. As a start's (t-5903), the worktree cap's check and record are one step without
the lock, so two such launches at once may pass the cap by one. Measured on gmktec
(`split_start_tests::measure_the_lock_held_by_a_terminal_folder_launch`: 40 AgentLaunches of a `sh` agent each, 5 ms apart, a probe on
the lock every 2 ms; debug build, own scopes, two rounds, load 3–5):

| 40 terminal AgentLaunches | in the folder | separate, worktree under the lock | separate, worktree without it |
| --- | ---: | ---: | ---: |
| Lock held per launch, p50 | 3.2–4.0 ms | 27.1–28.5 ms | 4.2–4.3 ms |
| Lock held per launch, p90 | 4.6–4.9 ms | 29.8–31.3 ms | 4.9–5.3 ms |
| Probe's wait, p90 | 2.5–3.2 ms | 27.0–28.2 ms | 2.4–2.8 µs (most probes find the lock free) |
| Probe's wait, p99 | 4.1–8.7 ms | 28.9–31.6 ms | 3.7–3.8 ms |
| Probe's wait, max | 4.5–9.4 ms | 30.5–31.9 ms | 4.6–4.8 ms |
| All 40 launches | 0.35–0.37 s | 1.28–1.35 s | 1.32–1.33 s |

What is left under the lock is the spawn, about 3 ms of each launch, which stays there (t-10623 B, not built: it would carry a picked
conversation, a reused id and a prompt's room to a put-back, for a person's own launch).

**The spawn record is written without the lock, and the answer waits for it (t-10692, 2026-12-18).** The figures above run without
the node's spawn record (t-6465). A real node notes every terminal spawn there from the spawn's hook, under the lock. That note was a
durable file write, about 13 ms, so a launch held the lock 17 ms. That covers an AgentLaunch in a folder or in a separate worktree,
a terminal helper and a sign-in's terminal. Now the note only changes the rows in memory. The record's own writer thread makes the
durable write. Changes made during a write are written together next, and the latest rows win. Whoever answers the start waits for
that write after the lock is let go (`spawn_record::flush_noted`): a command's answer (`control::execute`), a helper's start
(`Spawner::launch_as`) and a sign-in's outcome. So the row is still on disk before any answer. A command that started nothing waits
for nothing, so terminal input never waits on another agent's write. A start nobody answers (a restart, a resume for mail) is written
just as soon, but nothing waits for it. Dropping the record writes what is left. The same `measure_the_lock_held_by_a_terminal_folder_launch`,
with the record in a real folder, measured on gmktec (debug build, own scopes, 40 launches, two rounds, another agent's load loops on
two CPUs):

| With the spawn record on disk | Before (note writes under the lock) | After (writer thread, answer waits) |
| --- | ---: | ---: |
| Lock held per launch, p50, in place | 17.1–17.4 ms | 4.6–4.9 ms |
| Lock held per launch, p50, separate worktree | 17.3 ms | 4.4–4.8 ms |
| The hook (identity read + note), p50 | 12.9–13.1 ms | 0.14–0.15 ms |
| The answer's wait for the row, lock let go, p50 | — | 12.7–12.8 ms |
| Probe's wait, p99 | 16.8–24.4 ms | 3.7–4.9 ms |

A start's own latency is unchanged: it still waits for its write, only no longer holding the lock. A node's `AgentStarted` is recorded
at the put-back, under the lock, so it can now go out up to one write (~13 ms) before its row is on disk. A node killed in that window
leaves the process unrecorded, which is the same instant as before: the spawn has returned and the write is not done.

**The spawn record is written without syncs, and on Linux before the agent runs (t-10976, 2026-12-19).** The record only has to
outlive the node being killed, which the kernel's copy of a write does; a power loss or a hard reset ends every process it could
name, and the boot id tells such rows apart. So it is written with `write_private_quick` (a private file renamed over the old one, no
sync of the file or its folder): this drops t-10692's durable-write wait. On Linux a node's own terminal start goes through the start
step, which runs nothing before it has its plan: the node writes the row, and waits for it, after the step exists and before its plan
(`PtyConfig::spawned`), so the agent's program never runs unrecorded. That wait is under the lock for a launch that spawns under it
(an AgentLaunch in place): one quick write. Measured on gmktec (debug build, own scopes):

| | Before (synced write) | After (quick write) |
| --- | ---: | ---: |
| A note and the wait for its write, p50 (`measure_a_note_in_a_file_backed_record`, 200) | 12.7–12.8 ms | 0.12 ms (p90 0.17, max 0.44) |
| The answer's wait for the row, lock let go, p50 (`measure_the_lock_held_by_a_terminal_folder_launch`, 40 × 2) | 12.7–12.8 ms | 0.36 ms |
| Lock held per launch with the record on disk, p50, in place / separate worktree | 4.6–4.9 / 4.4–4.8 ms | 4.1 / 4.2 ms |

So a terminal start is answered about 12 ms sooner. The fork path (macOS; a test build on Linux) writes the row once the spawn
returns, as before, only quicker: the instant a kill leaves a process unrecorded there is now about 0.1 ms (`docs/backlog/follow-ups.md`).

**A start's manifest reload (t-10929, 2026-12-19).** Before each `agent.start` (and `agent.kinds`, a launch, resume, restart and the
prompt launches) the node read its manifests again: all 48 kinds parsed, and every kind's detectors built under the supervisor's
lock. In a debug build under CPU load that was about 90% of a start's time (t-10916, `docs/backlog/follow-ups.md`). Now a reload
compares the folder's `.toml` files (name, size, modified time) and the kept detection-rule list with what the last clean load read,
and loads nothing when both are the same; a load with a problem (a file that does not parse or cannot be read, a rule entry not used)
is not remembered, so it is tried again on the next start. When it does load, the detectors are built before the lock is taken.
Release build on gmktec (CPUs 4-15, 200 reloads each, base `8a3ece786` against the change):

| | base | t-10929 |
| --- | ---: | ---: |
| A reload with nothing changed, p50 / p95 | 22.0 / 26.0 ms | 0.047 / 0.069 ms |
| Supervisor lock held to register a load's kinds, p50 / p95 | 5.3 / 6.4 ms | 0.38 / 0.59 ms |

### The web client after UI rounds 3–5, against 0.3.60 (t-4447, 2026-12-08)

Rounds 3–5 changed Home, the pane head card, the status bar, Team chat and the shell's chrome. Measured on blackview (Linux 7.0,
headless Chromium with software frames, 1440×900), alone on the machine: release builds of `v0.3.60` (`48e61fecc`) and main
(`ec45b94c7`), each with its own built window and its own copy of the three scripts (their measuring code is the same; only the way to
Layout and the Office differs since t-4268). `perf-panes.mjs 4`, `perf-office.mjs 6 10` and `perf-relay.mjs 20` (`PERF_KEYS=500`) ran
under both frames (`AGORA_E2E_FRAME=shell|old`), three rounds with the versions alternating. The figures are the median of the three
runs, 0.3.60 → main, shell frame / old frame.

| Measure | 0.3.60 → main (shell) | 0.3.60 → main (old) | Budget |
| --- | --- | --- | --- |
| six panes flooding: frame p95 / max, long tasks | 16.8 → 16.7 / 16.8 → 16.8 ms, none | 16.8 → 16.7 / 33.3 → 33.3 ms, none | 60 fps, no task > 50 ms |
| four panes flooding: frame p95 / max, frames over 33 ms | 16.8 → 16.8 / 33.4 → 33.4 ms, 1 → 1 of ~72 | 16.7 → 16.7 / 33.4 → 33.4 ms, 1 → 1 | no task > 50 ms |
| one pane flooding: drained at the page | 5.6 → 5.6 MB/s | 5.6 → 5.6 MB/s | — |
| key → echo drawn, five quiet: p50 / p95 | 3.9 → 3.9 / 34.8 → 34.7 ms | 3.7 → 4.1 / 34.7 → 34.6 ms | ≤ 16 ms + headless pacing |
| key → echo drawn, five flooding: p50 / p95 | 4.0 → 4.8 / 34.4 → 34.8 ms | 4.4 → 4.3 / 34.5 → 34.6 ms | ≤ 16 ms + headless pacing |
| page JS heap, six panes after 244 MB | 61 → 51 MB | 59 → 63 MB | — |
| Office, 6 flipping agents: callback p50 / p95 / max | 0.6 → 0.6 / **0.8 → 1.7** / 2.3 → 2.4 ms, none over 8 ms | 0.6 → 0.6 / 1.0 → 1.0 / 4.0 → 5.3 ms, none over 8 ms | well under a frame |
| relay, key → echo frame back: p50 / p95 / p99 | 0.8 → 0.8 / 1.2 → 1.2 / 1.5 → 1.4 ms | 0.8 → 0.8 / 1.2 → 1.2 / 1.5 → 1.4 ms | ≤ 16 ms (same machine) |
| relay, key → screen text grows: p95 | 18.5 → 18.5 ms | 18.5 → 18.4 ms | ≤ 16 ms + headless pacing |
| relay, one / four panes flooding at the page | 29.3 → 29.4 / 35.4 → 35.1 MB/s | 29.4 → 29.0 / 36.3 → 35.7 MB/s | — |
| relay, hub CPU per MB sent (four panes) / RSS | 25.1 → 24.0 ms / 39 → 39 MB | 23.9 → 23.9 ms / 39 → 39 MB | hub ≤ 300 MB |

No measure moved past a budget, and none moved outside the spread of its three runs but one: the Office's callback p95 under the shell
frame, 0.8–1.0 ms on 0.3.60 and 1.7–1.8 ms on main in every run (the same canvas, 762×795; the old frame's whole-window Office did not
move). It is under 2 ms against an 8 ms mark, so it is recorded, not a card. The echo p95 of about 35 ms in both versions is the
headless frame pacing that "Many panes in a real browser" above describes (two software frames), not the window; the relay's screen-text
p95 of 18.5 ms is that pacing too (it read 15.6 ms on `5029403fd` with the same scripts). The Office's long tasks (105–160 a run,
65–115 ms) are swiftshader drawing WebGL in software, as before. At 4 MB per pane the five floods end before the echo step's keys, so
that step measures the echo, not input against output: `perf-panes.mjs 16` does that ("Many panes" above).

### The Office's first picture without a graphics card (t-19515, 2027-01-02)

AERO, Chrome 159 drawing in software, two agents, 1440 × 900, no load. From the press on the Office until the first picture is drawn
(a fence passes), median of three, in milliseconds. Without a graphics card the window shows no new frame meanwhile.

| What the picture has | Drawn after |
| --- | --- |
| Before: the room's light at 256 a side | 2566 |
| The room's light at 128 | 1856 |
| **Now: at 64** | **1695** |
| At 32 | 1622 |
| No room light (it looks clearly different) | 1356 |

The light is made anew at every opening, on the graphics card or in its place. At 64 no pixel of the campus, of a floor or of a near view
differs by more than 8 of 255, in both themes; at 16 the light breaks. Shadows, smoothing and a smaller picture won 0.1 to 0.3 s each in
one run and stay as they were. On a computer with a graphics card none of this was measured.

### The 3D Office while agents change state (t-635, 2026-12-01)

white measured the 3D Office on WHITE (Edge 158 and the desktop app's WebView2, RTX 5080, a throw-away hub, 6 agents flipping
between working and idle every 1.2–2.1 s). With the agents idle the office draws in at most 1.3 ms. With them flipping, its draw
rose to p95 10.6–13.5 ms, with a maximum of 14.7–20.1 ms and one 105 ms long task. The cause: the scene's geometry key held each
desk agent's state, so every change of state disposed and rebuilt the whole campus. Under a terminal flood the stalls are the
terminal panes' (p95 230–436 ms with or without the office), not the office's.

Since 2026-12-01 a change of state repaints the desk tint, its two state lines and the agent's mark in place (one instance colour
each). Measured with `scripts/perf-office.mjs 6 10` on blackview: headless Chromium, a throw-away hub and node, 6 flipping agents,
every requestAnimationFrame callback timed for 10 s, two runs each, alternating base and head:

| | Callbacks over 8 ms | Slowest callback | Long tasks |
|---|---|---|---|
| Before (origin/main 4878592f5) | 13 / 17 | 35.4 / 33.6 ms | 13 / 17 (up to 170 ms) |
| After | 0 / 0 | 0.8 / 0.7 ms | 0 / 3 (up to 52 ms, outside the office's callbacks) |

The idle office still runs a 60 Hz requestAnimationFrame and draws about 30 times a second for its ambient motion; "Pause
motion" stops it.

Over the whole window (the title bar's map button, t-634 F2), the desk labels are placed without covering each other: their sizes are read once
per rebuild, and their positions are written each frame without a layout read. `perf-office.mjs` on blackview with 6 flipping agents measured
the office's callbacks at p95 0.6 / 1.4 ms and at most 2.6 / 2.0 ms, in a pane (canvas 394×473) and over the whole window (1136×863). The
whole-window run also shows one long task per frame (up to about 150 ms). That is headless Chromium drawing WebGL in software (swiftshader),
whose cost grows with the canvas: a 0.28 MP canvas over the window gave 81 long tasks, the pane's 0.19 MP gave 1. The office's own work
stays under 3 ms. On real GPUs (white's RTX 5080, mac's Apple GPU) the frame interval holds at 16.8 ms; a whole-window run there is the
number to keep.

The floor's Labels choice "All" (t-3116) draws every desk's label, at most `DESK_LIMIT` (9), through the same placement and leader
pass as "Busiest 4". `perf-office.mjs` with `AGORA_PERF_FLOOR=1` on blackview (whole window, 1136×863), base "Busiest 4" vs head "All":
6 agents p95 1.60 / 1.60 ms, max 2.10 / 2.20 ms; 40 agents p95 1.80 / 1.80 ms, max 1.90 / 1.90 ms; no callback over 8 ms.

The scene's budget is its limits, not the fleet's size (`directory.ts`): at most `CAMPUS_LIMIT` (12) machines on the campus,
`FLOOR_LIMIT` (4) projects in a building and `DESK_LIMIT` (9) desks on a floor (`CAMPUS_DESKS`, 3, on a campus floor). Past a limit the
same lists choose for the scene and its tags (t-6313 O1): an agent who needs you, its floor and its machine, the one chosen and a
route's ends are always drawn; an offline machine takes a lot only after every online one; everything else keeps its name order, so a
place shown keeps its slot. 10 and 100 agents on a floor draw the same 50–52 calls; each campus machine adds about 23 calls and 50k
triangles ([the review](../reviews/2026-12-11-office-review.md#6-performance)).

A narrow stage (under 28rem, t-3145) gives the scene insets for its title bar and controls: the campus fit keeps them free, and the label
pass holds tags between them and moves one that lands on another beside or under it (a few steps at most). A wide stage has no insets;
its only new work is the "+N" tag's free-place check against the tags already placed. `AGORA_PERF_NARROW=1 AGORA_PERF_VIEW=360x780`
measures the narrow stage (the window keeps its desktop layout at a phone's width). On blackview, 40 agents, 10 s, three builds
interleaved (before the insets, with them, with the floor's narrow labels), callback p95: floor "Busiest" 1.30–1.50 / 1.30–1.50 /
1.30–1.40 ms, floor "All" 1.20–1.30 / 1.20–1.30 / 1.20–1.40 ms, campus 0.70–0.80 / 0.60 / 0.60–0.70 ms; no callback over 8 ms. On the
whole window (1136×863, 40 agents) the floor's p50 stayed 1.2–1.6 ms and its p95 moved within 1.6–2.6 ms on both builds.

The campus refresh (t-651) keeps scenery instanced and uses beveled figures only at floor scale.
The oak texture is a 56 KiB asset fetched when the 3D view opens and shared by its floor batches.

The tighter campus fit and perimeter parks (t-652) are computed on scene rebuild. The camera fits
again on reset, resize or a change to the campus bounds while it is at its default position.
In a 10 s headless Chromium run on blackview (1136×863, 6 agents changing state), the callback
p95 was 1.30 ms on the previous build and 1.00 ms with the new campus. Both runs had zero callbacks
above 8 ms.

Articulated figures (t-654) update eight limb matrices in the existing figure draw at floor scale.
With `AGORA_PERF_FLOOR=1 AGORA_PERF_VIEW=1024x768 node scripts/perf-office.mjs 6 10` on blackview
(headless Chromium, 748×731 canvas), callbacks measured 2.20 ms p95 on the previous build and
1.80 ms with the new motion. One callback exceeded 8 ms on the previous build and none did on
the new build.

Contact shadows and foot placement (t-671) add one instanced draw on a selected floor and share
the scenery's soft shadow texture. The mesh uploads only when a projection changes. In the same
six-agent Chromium floor test, the callback p95 was 1.10 ms on the baseline and 1.10–1.40 ms
across two runs with the change. No callback exceeded 8 ms.

Separate workstation designs (t-675) use the existing instanced prop batches. Each desk still
updates only its mat and two screen indicators when state changes. In the six-agent Chromium
floor test the callback p95 was 1.60 ms on the baseline and 1.30 ms with the new desks. No
callback exceeded 8 ms.

The attention pulse (t-810) repaints the existing amber strip colours every 1.2 s, and stops when motion is
disabled or the scene is hidden. Measured on blackview with headless Chromium and a 748×731 canvas using
`AGORA_PERF_NEEDS_YOU=1 AGORA_PERF_FLOOR=1 AGORA_PERF_VIEW=1024x768 node scripts/perf-office.mjs 6 10`.
Five agents alternated between working and idle, and one held a pending approval. Each round measured the
original base, the new main, and the rebased change with the same hub and node binaries and no Cargo or rustc running.

| Build | Callback p95 | Slowest callback | Callbacks over 8 ms | Long tasks |
|---|---|---|---|---|
| Original base (688d88228) | 1.80 / 1.60 ms | 2.30 / 11.70 ms | 0 / 1 | 95 / 103 (up to 123 ms) |
| Rebased parent (416e6339a) | 1.90 / 1.50 ms | 3.40 / 1.80 ms | 0 / 0 | 88 / 104 (up to 148 ms) |
| Attention pulse | 1.60 / 1.30 ms | 4.80 / 1.70 ms | 0 / 0 | 90 / 107 (up to 175 ms) |

### Commands through the hub while another machine floods output (architecture review R5)

`crates/agora-hub/tests/flood_latency.rs` (release, `--ignored`; a real hub on loopback, Linux, 4 runtime threads): a window sends an
`agent.list` to one machine every 5 ms, 400 times, and times the answer, while another machine writes 4 KiB terminal frames as fast as
the hub takes them to a window (about 1.5–1.8 GB/s). This times the hub's share of the remote keystroke budget (≤ 5 ms).

| Flood | Before | After |
|---|---|---|
| none | p50 21.4 ms, p99 21.7 ms | p50 0.21 ms, p99 0.45 ms, max 0.7 ms |
| to another window | p50 21.1 ms, p99 21.3 ms | p50 0.21 ms, p99 0.41 ms, max 1.3 ms |
| to the same window | p50 21.1 ms, p99 21.4 ms | p50 0.21 ms, p99 0.62 ms, max 3.8 ms |

The flood never slowed a command: the 21 ms was the window's loop, which sent a node's answer only at its next 20 ms tick (`PUSH`).
The loop now wakes when an answer arrives (`server.rs::an_answer`); a non-ignored test keeps the median of 20 round trips under 10 ms.
Live events to a window still go out at that tick (the subscriber queue is a blocking channel): up to 20 ms on top of the state and
approval budgets, which they meet.

### Measured through the hub in the terminal client (ADR-0063)

`agora tui` (release build, macOS on Apple silicon) against a hub and a node on the same machine, driven in a 160×40 pseudo-terminal:
a key is written to the console, which sends it to the shell agent through the hub, and the time runs until the echoed character is
in the console's output. The flood row times the console's own answer (Ctrl K drawing the palette) while the agent's tab streams
`yes … | head -c 50000000`.

| Budget | Result | Note |
|---|---|---|
| Keystroke → echo, same machine, ≤ 16 ms p95 | p50 3.6 ms, p95 4.6 ms, max 13 ms | 100 keys, 20 ms apart |
| Input outranks output | palette drawn p50 4.1 ms, p95 6.2 ms, max 6.8 ms during the flood | 100 times |
| Idle CPU | 0.2% with a terminal tab open and nothing typed | 10 s |

The first wiring measured the echo at p50 33 ms: frames were capped at 25 a second, a key that only went to the agent still drew a
frame (holding the echo back by up to one more frame), and the loop slept 15 ms on the hub while a key waited on stdin. Now frames are
capped at 60 a second, a key that changes nothing on screen draws nothing, and while the user types (a key in the last second) the loop
reads keys every 2 ms; idle, it sleeps as before.

### Large lists: the static agent tree and a large diff (architecture review R6, 2026-11-14)

`node scripts/perf-tree.mjs` starts a hub on a throw-away home, seeds it with `scripts/perf-seed-agents.py` (machines x projects x
agents; `AGORA_PERF_FLEET`) and measures the tree in headless Chromium (software rendering, 1440x900). No node connects and no
terminal streams: the seeded machines are offline after the hub opens. Existing artifacts can be supplied with
`AGORA_PERF_BIN` and `AGORA_PERF_WEB_DIR` instead of building another target.
`PYTHON` selects the Python executable (default `python3`); Windows can set it to `python`, with `AGORA_PERF_BIN` pointing to
`agora.exe` and `CHROME` to the Chromium executable. `PW_DIR` names the directory containing `node_modules/playwright-core`.
Repository and executable paths may contain spaces. Cleanup waits for the temporary hub to exit before removing its files.

The warm reload timing (`domRowsReadyMs`) ends when the fleet is loaded and its first rows reach the DOM. The list is
found by `nav[data-agent-count]`; without one the script fails and says what it saw. Picking measures from a programmatic click on a visible row to the next frame after scrolling to it.
Filtering measures Explorer's local state (`filterToFrameMs`).

The historical measurements after #557 used fixture input counts for projects. The fixture needed worktree events to associate
those projects with agents in the client. The corrected benchmark below checks the projected counts in Chromium.

After #557, the Long Tasks observer reports results by phase. Each entry belongs to the phase in which its task started;
the original scroll phase included returning to the top and a settling frame. The current phase checks that scrolling reaches
rows at the bottom. Pending observer records are drained after the final phase. The script reports scroll, pick, filter and
outside-phase counts separately, with their total. Evidence and the original post-scroll control:
[measurement record](../reviews/0557-perf-phases.md).

| Static fleet | Reload → DOM rows ready | Scroll frame gap, p50 / p95 | Pick → frame, p50 / p95 | Filter → frame, p50 / p95 | Long tasks: scroll / pick / filter | Tree DOM / heap |
| --- | --- | --- | --- | --- | --- | --- |
| **500 agents**, 50 projects, 10 machines | 139 ms | 16.9 / 24.4 ms | 29.0 / 37.4 ms | 21.3 / 31.3 ms | 0 / 0 / 0 | 3 810 nodes / 11 MB |
| 2 000 agents, 100 projects, 20 machines | 395 ms | 62.0 / 93.8 ms | 82.4 / 93.2 ms | 75.6 / 111.5 ms | 89 / 10 / 26 | 14 820 nodes / 38 MB |

The 500-agent static case stays below the 50 ms selection budget and has no long tasks, but its slowest frame tail misses a
60 Hz interval. The 2 000-agent case clearly misses both scroll and selection budgets. These runs do not certify the budget for
busy live fleets or change any budget; larger-tree work still needs measurements of those workloads and windowing where required.
The old scroll long-task count included later picks and filters and is superseded by these phase-specific results.

**Explorer windowing (#1126).** At 120 agents, Explorer renders agent rows in batches near its scroll area. Group headings remain available,
and the focused and selected batches stay mounted. Rows keep their identity when an earlier row is added or removed. Each group has one
list, and a mounted item carries its position and the full group size. Browsers without the visibility or size observers render the whole
list. A batch not drawn yet stands at the height per row of the first batch measured in the same view, and when a batch turns out higher or
lower, the list scrolls by the difference before the paint, so the rows in sight stay where they are. While the view glides
(a wheel, a finger) no place is written, since that can end the glide: a margin on the list's first child holds the rows, and once the view
rests it becomes a scroll of the same size in one step. What the observers of one frame ask
for is done once, at the start of the next one, for all lists in the view. The rows in sight also stay when an agent above them begins to
ask and its row takes more lines: each drawing of a list that is not at its top notes where the rows in sight stand and puts them back
(`HoldSight`). A list entered from its end no longer jumps on the way up, and
sent to its end it stands there (`listEstimate.test.tsx`, `scripts/e2e-long-list.mjs`). The table records two paired Chromium runs with the
corrected fixture and the same benchmark script. Both builds showed 500 agents, 50 projects and 10 machines. Picking waits for a visible row
after moving the scrollbar. The click-to-frame timer starts when the row is ready. The runner counts samples that need more than two
settling frames.

| Metric | Before windowing | With windowing |
| --- | --- | --- |
| Initially mounted agent rows | 500 | 30 |
| Explorer DOM nodes | 8 200 | 918 |
| Scroll frame gap, p50 | 40.7–42.0 ms | 16.6–16.7 ms |
| Scroll frame gap, p95 | 50.9–51.8 ms | 17.4–17.8 ms |
| Pick → frame, p95 | 62.8–69.8 ms | 20.9–22.2 ms |
| Long tasks while scrolling | 3–8 | 0 |

The median reaches one 60 Hz interval in this fixture. The p95 remains just above 16.7 ms. Both builds reached the end of the
tree and visited 20 agent rows with 40 consecutive Tab presses.

**A pick styles what it changes, not the page (t-16363).** By 0.3.108 a pick had grown to three times its budget, and the time was the
browser's: it worked out the style of the whole page two or three times in one pick. Two things made it do so. Every composer that came or
went wrote `--composer-clear` on the page's root, and a custom property there styles every element anew; it is on the banner that reads it
now. And two `:has()` rules (the list head's and the phone subtitle's, which cost in the wide window too) are plain rules now. Middle of 8 picks a
run, three runs with Chromium and one with WebKit, both builds on one machine (gmktec-ubuntu, headless, software drawing, other work beside):

| Pick → frame, middle | Before | After |
| --- | --- | --- |
| 500 agents, Chromium | 183–197 ms | 46–62 ms |
| 30 agents, Chromium | 81–88 ms | 25 ms (one run 55) |
| 500 agents, WebKit | 218 ms | 56 ms |
| 30 agents, WebKit | 142 ms | 37 ms |

So nothing that comes and goes with an agent writes a style on the page's root: `src/design/pickCost.test.ts` names who may, and
`scripts/e2e-banner-clear.mjs` fails on any such write at a pick.

**The root is told what it holds, it does not look for it (t-17773).** Four rules hung on the page's root with `:has()`: two for the phone,
one for the shell and one for the banner. With such a rule the browser styles the whole page anew at every element that comes or goes
anywhere, and since 0.3.112 a pick puts the conversation's tools in the head a step later, so it paid twice. The phone, the shell and the
banner now mark the root themselves (`useRootMark`, `src/design/rootMark.ts`: `data-has-phone`, `data-has-shell`,
`data-has-attention-banner`), in the same commit that draws them, so the first frame is right, and the mark goes with the last one that
asked for it. (The banner's rule and mark are gone since: the Office never has the banner over it, t-17923.) Middle of 12 picks among 500 agents, three rounds in turn (AERO, Windows, headless Chrome 159):

| Pick → frame, middle | Round 1 | Round 2 | Round 3 |
| --- | --- | --- | --- |
| 0.3.111 | 70 ms | 71 ms | 72 ms |
| With the four rules | 100 ms | 93 ms | 101 ms |
| With the marks | 40 ms | 47 ms | 46 ms |

The phone's Machines → All gains less (390 px, processor slowed four times, 10 machines): 330, 301 and 352 ms became 276, 275 and 302 in one
set of three runs; in another 497, 524 and 357 became 461, 464 and 357. The first load is the same within its spread. `pickCost.test.ts`
fails on a rule that asks the root what it holds.

**A board with many cards (t-17870).** `scripts/perf-board.mjs` opens a board of 300 cards (90 drawn, 5 244 elements) among 500 agents,
drags a card for 60 frames, opens and closes a card, and watches while agents work. AERO, Windows, headless Chrome 159, 1440 px, three
rounds in turn, each change against the window without it; `x4` is the processor slowed four times.

| Middle of a round | Before | After |
| --- | --- | --- |
| Open a card | 160, 141, 138 ms | 100, 89, 92 ms |
| Open a card, x4 | 1272, 1228, 1497 ms | 772, 826, 800 ms |
| Close a card | 212, 183, 206 ms | 193, 190, 182 ms |
| Drag, script a frame | 8.1, 8.6, 8.8 ms | 3.0, 3.1, 3.1 ms |
| Drag, all work a frame, x4 | 136, 115, 110 ms | 79, 83, 82 ms |

- **One rule styled the page anew at every dialog.** `.flow-page-grid[data-many] > :last-child > :first-child` names neither the parent nor
  the child it means, so an element put into the page's body, or taken out of it, made Chrome style everything again: 44 ms for one
  empty `div`, 1.2 ms since the parent has a name. `pickCost.test.ts` fails on such a rule.
- **The dragged card's picture moves by its own style.** The pointer's place was state of the board, so every frame drew every card. The
  board is drawn now only when the place the card would drop on changes. On this board, one machine's own, a card has no place among the
  others to drop on, so the figures hold no redraw for such a place.
- **Keeping unchanged cards from being drawn again showed no gain** and is not in: a press costs style, not script, and comparing two tasks
  by value can miss a change, since the view is written in place.
- **What was left of a press was style too, and is gone (t-18067).** Opening took 96, 90 and 96 ms and takes 42, 39 and 39; closing took
  183, 210 and 211 and takes 36, 37 and 37 (AERO, 1440 px, 5 262 elements, middle of five, three rounds in turn). A menu gains nothing.
  Two things made it. Thirteen rules for "something beside anything" (`.set-card > * + *`, `.set-list > li + li`): the browser cannot tell
  where they belong, so an element put into the body or taken out made it style the page, or every `li`, again. They read
  `li:where(:not(:first-child))` now and draw the same. And the dialog library writes `pointer-events` and the width of the scroll bar on
  the body, which every element inherits: the app's root has its own `pointer-events`, and the width is registered as not inherited.
  The page behind stays out of reach because each dialog lies on an overlay over the whole window. `design/wholePage.test.ts` fails on
  such a rule and on a window dialog without the overlay.

**One change makes the list of agents once (t-17994).** The requests, the messages and the boards each made the whole list of agents again,
seven times for one change, and that was half of the window's work. The window hands them the list it has just made; there is no cache,
since the view is written in place. The command palette's rows are made only while it is open. `src/appOneChange.test.tsx` counts both.
Main thread, ms of each second, about five changes a second, three rounds in turn (AERO, Windows, headless Chrome 159, 1440 px; light file
work of another agent may have overlapped some samples):

| Page and agents | Before | After |
| --- | --- | --- |
| Home, 500 agents | 123, 120, 128 | 50, 47, 49 |
| Home, 76 agents | 31, 34, 34 | 21, 22, 24 |
| A board of 90 cards, 500 agents | 196, 181, 186 | 117, 119, 119 |
| A board of 90 cards, 76 agents | 72, 78, 68 | 53, 58, 54 |

**Whose project an agent is, is worked out once for each name (t-18968).** The list of projects beside a board folded two project names for
each project and each agent at every change. `net/projectIds.ts` remembers the answer for up to 1,000 names. A board of 90 cards with 500
agents, about four changes a second, ms of each second, three rounds in turn (AERO alone, headless Chrome, 1440 px, not minified): 130, 131
and 137 before, 114, 122 and 111 after. Home stays as it was (54 to 56). Tried and left out: measuring a lane's edge outside the drawing,
which the profile gave 10 ms, came to 115, 111 and 112: within the spread of the rounds.

**A diff of 10 000 changed lines** is drawn as a window since #511, in the review screen and in `DiffDialog` (it uses the same
`ChangesView`): `scripts/e2e-changes-large.mjs` opens a file rewritten whole (20 000 rows), Show all and side by side with **no
main-thread task over 50 ms** and 72 rows in the DOM.

### xterm.js against a WebAssembly emulator (decides ADR-0017's open choice)

`scripts/terminal-compare` feeds identical bytes to xterm.js (DOM renderer and the WebGL addon) and ghostty-web 0.4.0 (Ghostty's
parser compiled to WebAssembly, xterm-compatible API) in the same headless Chromium (software GL), 20 MB per flood in 16 KB
writes with up to 64 in flight:

| Engine | Plain output | Colored output (SGR) | `write` of one key | Frame after it | Heap |
| --- | --- | --- | --- | --- | --- |
| xterm.js, DOM renderer (what the app ships) | 52 MB/s | 50 MB/s | 0.1 ms p50 / 0.2 p95 | 13 ms p95 13.5 | 14 MB |
| xterm.js + WebGL addon | 32 MB/s | 25 MB/s | 0.1 / 0.2 ms | 13 / 13.6 ms | 18 MB |
| ghostty-web (WebAssembly) | 37 MB/s | 32 MB/s | 13.6 / 14.1 ms | 30 / 30 ms | 13 MB |

None produced a long main-thread task. **Decision: keep xterm.js with the DOM renderer.** It is the fastest of the three here, it meets
every client budget measured above, and the WebAssembly emulator was slower on throughput and added a frame to each keystroke (it
paints on the animation frame; xterm.js updates the DOM synchronously). The WebGL addon is slower under software GL; with a real
GPU it may win on very large screens, which this headless setup cannot show, so it stays an option behind the `TerminalRenderer`
interface rather than a default. Caveats: one machine, software rendering, ghostty-web is a young package, and the figures
say nothing about text shaping (complex scripts), where Ghostty's parser is stronger; if that matters to users the swap is one
file (`apps/web/src/terminal/renderer.ts`).

**Revisited, 2026-11-17 (`docs/ux/terminal-fidelity.md`): the default stays the page's drawing; the graphics-card renderer is an opt-in setting.** The table above stands (32 against
52 MB/s under software GL, one frame after a key either way, no long task). What it did not measure is whether the drawing is right:
with the page's own text drawing, a block of full-block characters has 7.4% of its area empty at row height 1.1 and 1.9% at 1.0;
with the addon it is 0.00% at 13, 14 and 15 px (`scripts/terminal-fidelity/run.mjs`). It is not the default because a real GPU and a
scaled (high-density) screen were not seen (the headless browser's canvas stays at 1x there and draws nothing), a browser allows about
sixteen graphics contexts per page, and the fallback to the page's drawing on a lost context blanks that pane for a moment.

### Key-to-echo under flooding panes (t-5963, 2026-12-11)

`a116b7de3` added `biased; select!` in `crates/agora-hub/src/server/client.rs`, `crates/agora-hub/src/server/node.rs`, and
`crates/agora-node/src/uplink_client.rs`, plus `terminal_fanout::continuous_input_does_not_starve_output`. On
`agora-bench pipeline --floods 3/8/16`, all phases stayed <= 16 ms p95 and phase 5 at 16 floods moved from `8.09 ms` to `6.42 ms`; on
`node scripts/perf-panes.mjs 16` (3-run median), `key->echo` p95 moved from `72.3 ms` to `65.5 ms`.

A follow-up window prototype (`/tmp/t5963-win-fg/`: `TerminalWriteScheduler` in `writeScheduler.ts`, `writeScheduler.test.ts`,
`TerminalView.tsx`) wrote the focused pane immediately and deferred non-focused panes to one shared `requestAnimationFrame` capped at
256 KiB per frame without reordering or dropping. Measured 3x before (`a116b7de3`) vs 3x after on a quiet `blackview` window with
`node scripts/perf-panes.mjs 16` (`PERF_SPLIT`, flooding phase, 60 keys, 3-run medians):

| Metric | Before (`a116b7de3`) | After (`win-fg`) |
| --- | --- | --- |
| `key->echo` | p50 30.1 / p95 71.0 ms | p50 33.6 / p95 67.6 ms |
| `out->back` | p50 1.9 / p95 31.9 ms | p50 2.0 / p95 30.5 ms |
| `out->answer` | p50 1.3 / p95 37.2 ms | p50 1.6 / p95 22.7 ms |
| `back->drawn` | p50 19.1 / p95 53.9 ms | p50 23.9 / p95 45.7 ms |

**Dropped:** `key->echo` p50 regressed (`30.1 -> 33.6 ms`) and the `p95` gain (`71.0 -> 67.6 ms`) is within 3-run noise.

### Client-side `back->drawn` under flood (t-6285, 2026-12-11)

1. **Quiet Chromium CPU profile (`blackview`, `perf-panes.mjs 16`, `4717.5 ms` sampled during 60-key flood):**
   - All 6 panes in `Six (3 × 2)` are visible (`251×415`, 0 hidden/covered).
   - `(program)` (Blink layout/paint/compositing): `1154.3 ms` (`24.5%`).
   - `@xterm/xterm`: `460.5 ms` self (`9.8%`), `parse` inclusive `830.2 ms` (`17.6%`), `_innerWrite` inclusive `480.2 ms` (`10.2%`), `print` self `145.7 ms` (`3.1%`), `copyFrom` `53.0 ms` (`1.1%`), `scroll` `49.9 ms` (`1.1%`), `createRow` `15.6 ms` (`0.3%`), `replaceChildren` `15.8 ms` (`0.3%`).
   - App/net/React: `live.ts` `28.7 ms` (`0.6%`), `renderer.ts` `12.9 ms` (`0.3%`), `react-dom` `5.6 ms` (`0.1%`).
2. **Candidate 1 (`WebglAddon` default `gpu: true`):**
   - Headless software GL (`blackview`): stalled at `1 pane(s) flooding` (`perf-panes.mjs` watches `.xterm-rows` text, which WebGL does not update).
   - Real GPU (`mac`, Apple M4 ANGLE Metal verified on all 6 panes, headed Chromium, common xterm `buffer/onRender->rAF` probe, 3x DOM vs 3x WebGL on `75307e476`): under flood `key->echo` `29.2/39.3 -> 29.0/39.5 ms`, `back->drawn` `27.0/38.8 -> 25.0/38.1 ms`, `out->back` `0.6/5.3 -> 0.9/7.2 ms`; quiet `key->echo` `19.5/35.8 -> 31.8/35.6 ms`. **Kept DOM default** (no tail win under flood; quiet p50 worse).
3. **Burst coalescing per pane per RAF (`PaneWriteBatcher` in `/tmp/t6285-batch-raf/`, focused `<= 256 B` immediate):**
   - `blackview` 3-run medians vs clean base (`perf-panes.mjs 16`): `key->echo` `27.7/66.2 -> 34.5/79.1 ms`, `out->back` `1.9/37.5 -> 2.5/29.9 ms`, `out->answer` `1.5/36.8 -> 1.7/28.4 ms`, `back->drawn` `20.6/52.7 -> 24.7/48.8 ms`. **Dropped** (`key->echo` p50 and p95 regressed).
4. **Non-visible / tabbed panes (Candidates 2 & 3):**
   - `apps/web/src/layout/Workspace.tsx` (`if (!f || !visible.has(p.id)) return null;`) already unmounts inactive tabs, so hidden tabs do not mount `TerminalView` or `xterm.js`.


### Terminal echo during a preview load (t-12641, 2026-12-22)

On gmktec-ubuntu (Ryzen 7 PRO 6850H), headless Chromium (Playwright build 1255) and a scratch node used the same local hub.
The browser connected directly to the hub. Only the node’s link to the hub went through a loopback relay. Terminal
and preview traffic shared that link. Each direction had one 256 KiB FIFO per TCP connection on the relay, with up to 4 KiB per chunk.
Each chunk took its size divided by the link rate to send, with half the stated RTT added in each direction.
A full queue stopped reads. TCP and Node.js buffers were additional, so the queue size alone does not bound
the delay. The model adds no packet loss or jitter. The queue alone takes about 419 ms to drain at 5 Mbit/s. The direct run used no relay.

Reproduce with Node.js 24, Python 3, a built web client and the binaries described in
[`browser-harness.mjs`](../../scripts/browser-harness.mjs). The measurements used the existing debug build
of 0.3.92 (a Linux test build on `d07fb02c6` with the t-12694 checkpoint patch, binary SHA-256 prefix `797a5bd91cc598af`, web entry `index-B-WxR7x3.js`).

```sh
export PW_DIR="$PWD/apps/web"
export CHROME="$HOME/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome"
export AGORA_TEST_BINARY="$PWD/target/debug/agora"  # or the equivalent binary in a separate target directory
for rate in 0 100 20 5; do node scripts/perf-preview-echo.mjs "$rate"; done
```

Each profile started with five warm-up keys. Each of three rounds then started with 30 HEAD requests through the same link model, timed from TLS readiness
to response headers. This estimates the idle round trip including hub processing. The terminal received 40 keys with the preview idle, then keys during one page load, 40 more
while idle and finally keys during a single 32 MiB download. The page fetched 240 uncached 64 KiB files,
six at a time. Load time includes navigation and ends after reading the last body. The driver waited 15 ms after each displayed echo
before sending the next key. A key counted in a load if it was pressed during the load, even if its echo came later.

A Python stand-in on a raw PTY printed a unique marker for each key. **Frame** measures keydown to the WebSocket message
containing that marker. **Display** runs to the next animation frame after the marker appeared in the terminal
rows, including headless frame scheduling. Values pool the three rounds and are in milliseconds.

| Mbit/s, RTT | Phase | Keys | Frame p50 / p95 / p99 / max | Display p50 / p95 / p99 / max | Load p50 / max |
| --- | --- | ---: | --- | --- | --- |
| Direct | before | 120 | 2.6 / 3.2 / 12.5 / 12.7 | 16.8 / 17.7 / 18.8 / 20.8 | — |
| Direct | page | 57 | 4.3 / 6.6 / 8.9 / 8.9 | 16.9 / 18.1 / 33.6 / 33.6 | 672.7 / 679.5 |
| Direct | after | 120 | 2.5 / 3.2 / 3.7 / 5.3 | 16.8 / 17.6 / 32.6 / 33.4 | — |
| Direct | download | 41 | 3.8 / 6.6 / 9.9 / 9.9 | 17.2 / 18.1 / 33.7 / 33.7 | 485.5 / 504.5 |
| 100, 2 ms | before | 120 | 5.1 / 6.6 / 20.1 / 27.3 | 16.9 / 18.1 / 49.5 / 50.5 | — |
| 100, 2 ms | page | 95 | 14.0 / 22.9 / 35.6 / 35.6 | 17.6 / 51.1 / 51.4 / 51.4 | 1381.6 / 1387.8 |
| 100, 2 ms | after | 120 | 5.1 / 5.9 / 6.2 / 6.7 | 16.9 / 17.7 / 31.4 / 33.1 | — |
| 100, 2 ms | download | 179 | 14.3 / 21.8 / 22.4 / 23.7 | 17.7 / 51.0 / 51.2 / 53.4 | 2750.7 / 2756.7 |
| 20, 20 ms | before | 120 | 23.5 / 25.0 / 41.6 / 41.9 | 50.2 / 51.1 / 51.3 / 51.3 | — |
| 20, 20 ms | page | 163 | 100.8 / 136.5 / 157.1 / 158.5 | 116.6 / 150.7 / 168.1 / 168.5 | 6765.1 / 6815.1 |
| 20, 20 ms | after | 120 | 23.3 / 23.8 / 23.9 / 24.0 | 50.2 / 51.0 / 51.3 / 51.3 | — |
| 20, 20 ms | download | 387 | 79.1 / 87.2 / 88.4 / 96.1 | 84.1 / 101.2 / 102.5 / 118.2 | 13606.6 / 13612.0 |
| 5, 40 ms | before | 120 | 43.6 / 44.6 / 53.0 / 53.4 | 50.4 / 67.3 / 67.4 / 67.5 | — |
| 5, 40 ms | page | 215 | 299.3 / 539.1 / 616.4 / 634.6 | 317.0 / 549.5 / 618.3 / 649.8 | 25709.6 / 25841.4 |
| 5, 40 ms | after | 120 | 43.4 / 44.3 / 44.5 / 61.7 | 50.4 / 67.1 / 67.3 / 67.5 | — |
| 5, 40 ms | download | 393 | 394.5 / 403.2 / 404.4 / 415.6 | 400.5 / 417.4 / 418.0 / 418.2 | 54118.2 / 54121.3 |

The median of the three per-round HEAD medians was 0.58 / 3.28 / 21.70 / 43.85 ms in table order. All 2490 measured keys had both a matching frame and a displayed echo.

**Typing slowed by more than 50 ms** at 20 and 5 Mbit/s during page loads. Median display time rose by
66.4 and 266.6 ms respectively and returned to baseline when the page finished. At 5 Mbit/s the single
download added 350.1 ms. The frame timings show most of the delay was present before rendering.
These are simulated links on one machine. The next comparison (t-12953) is aggregate preview pacing
versus the current relay, measuring the cost to page and download times too. No product pacing changed.

### Pacing previews while typing (t-12953, 2026-12-22)

Same gmktec setup as t-12641. Two debug builds from a private export of `3b2b8d558`, with and without
the prototype, used the same web assets and fixtures. Times below are milliseconds. Run
`scripts/perf-preview-echo.mjs` as above on each binary, adding arguments `long` (100 Mbit/s, 80 ms)
and `2` (2 Mbit/s, 60 ms). The 5 Mbit/s run also measures one key after a 2.5 s pause, 3.5 s into
another page load. At 2 Mbit/s, typing resumes and continues after that first key. The 2 Mbit/s and
`browser` checks are single runs. Other rows pool echoes across three rounds and report median load time.

The first queue measurement used the t-12641 binary and an instrumented relay at 5 Mbit/s, 40 ms.
During a page load its FIFO held a median 150 KiB (p95 242 KiB) and during a download 181 KiB
(p95 237 KiB), sampled every 20 ms. Linux reported no unsent TCP bytes in 4,344 samples about
55 ms apart. At estimated echo enqueue time (keydown plus 22 ms) the queue had a median 253 ms
of serialization left on the page and 351 ms on the download. Samples can miss short spikes.

The prototype shares a window across preview streams on one node uplink for two seconds after
terminal input. A 48 KiB fixed window added 36% to the page time at 100 Mbit/s, 2 ms.
The adaptive window uses the acknowledged rate multiplied by (recent minimum round trip + 30 ms),
with a floor of 48 KiB. Generation 1 hubs have echoed the PING payload since the first release
(`v0.1.0`, node handler in `c19113a1d`). Normal heartbeats keep their own schedule. Any valid
frame still counts for liveness. After four seconds without progress the node allows normal preview
traffic and retries pacing on input after five seconds. The node samples recent trips in two
ten-second buckets and keeps its estimate when typing resumes within ten seconds of the last key.
At startup the window can double when it holds back data and the measured trip is within 10 ms of
the minimum. The first longer trip ends that growth. Diagnostic builds logged these decisions.
All three 5 Mbit/s runs ended growth without doubling (42 to 74, 43 to 68 and 43 to 67 ms).
The 100 Mbit/s, 80 ms runs doubled the window eleven times in total.

| Mbit/s, RTT | Phase | Build | Keys | Frame p50 / p95 / p99 / max | Display p50 / p95 / p99 / max | Load p50 |
| --- | --- | --- | ---: | --- | --- | ---: |
| Direct | before | base | 120 | 2.6 / 3.2 / 12.0 / 12.1 | 16.8 / 19.7 / 34.2 / 34.2 | — |
| Direct | before | paced | 120 | 2.5 / 3.2 / 11.8 / 12.0 | 16.8 / 33.0 / 33.9 / 34.1 | — |
| Direct | page | base | 50 | 3.6 / 6.3 / 11.7 / 11.7 | 17.3 / 18.0 / 33.2 / 33.2 | 596.0 |
| Direct | page | paced | 55 | 4.3 / 6.6 / 7.4 / 7.4 | 17.0 / 19.1 / 33.0 / 33.0 | 648.1 |
| Direct | download | base | 41 | 4.2 / 7.0 / 18.4 / 18.4 | 17.5 / 34.0 / 50.6 / 50.6 | 498.5 |
| Direct | download | paced | 40 | 4.1 / 6.0 / 10.2 / 10.2 | 17.2 / 33.5 / 34.2 / 34.2 | 479.0 |
| 100, 2 ms | before | base | 120 | 5.1 / 6.1 / 14.9 / 17.6 | 16.9 / 17.7 / 33.4 / 33.7 | — |
| 100, 2 ms | before | paced | 120 | 5.1 / 5.9 / 14.2 / 14.5 | 17.0 / 30.1 / 33.6 / 36.6 | — |
| 100, 2 ms | page | base | 98 | 12.7 / 22.2 / 26.9 / 26.9 | 17.7 / 50.9 / 51.4 / 51.4 | 1400.1 |
| 100, 2 ms | page | paced | 97 | 12.9 / 22.0 / 30.4 / 30.4 | 17.6 / 51.2 / 51.4 / 51.4 | 1374.4 |
| 100, 2 ms | download | base | 175 | 14.9 / 21.7 / 23.7 / 26.5 | 17.9 / 51.0 / 51.3 / 51.3 | 2754.4 |
| 100, 2 ms | download | paced | 182 | 14.4 / 21.7 / 22.4 / 22.5 | 17.9 / 50.9 / 51.4 / 55.3 | 2750.0 |
| 100, 80 ms | before | base | 120 | 83.5 / 84.2 / 84.7 / 92.5 | 100.0 / 100.9 / 116.5 / 117.1 | — |
| 100, 80 ms | before | paced | 120 | 83.6 / 84.2 / 84.4 / 93.7 | 100.1 / 100.8 / 116.6 / 116.8 | — |
| 100, 80 ms | page | base | 187 | 84.1 / 88.4 / 90.0 / 91.6 | 100.3 / 101.6 / 117.3 / 117.8 | 7340.7 |
| 100, 80 ms | page | paced | 190 | 84.2 / 87.6 / 88.7 / 88.9 | 100.3 / 101.7 / 117.7 / 118.3 | 7429.0 |
| 100, 80 ms | download | base | 317 | 84.3 / 91.4 / 93.0 / 93.6 | 100.3 / 101.3 / 117.2 / 117.8 | 12234.6 |
| 100, 80 ms | download | paced | 318 | 84.1 / 91.1 / 93.2 / 94.6 | 100.3 / 101.3 / 117.4 / 117.7 | 12412.3 |
| 20, 20 ms | before | base | 120 | 23.5 / 24.6 / 32.9 / 33.2 | 50.2 / 51.0 / 51.5 / 51.7 | — |
| 20, 20 ms | before | paced | 120 | 23.5 / 25.1 / 33.1 / 43.6 | 50.2 / 50.9 / 59.1 / 66.6 | — |
| 20, 20 ms | page | base | 168 | 99.3 / 134.4 / 141.7 / 145.9 | 108.8 / 150.0 / 151.2 / 151.4 | 6496.0 |
| 20, 20 ms | page | paced | 242 | 53.1 / 67.7 / 73.2 / 76.8 | 66.9 / 83.6 / 84.2 / 84.6 | 6477.3 |
| 20, 20 ms | download | base | 387 | 78.8 / 87.2 / 88.7 / 98.5 | 84.1 / 101.1 / 101.6 / 102.5 | 13610.3 |
| 20, 20 ms | download | paced | 499 | 55.1 / 64.8 / 73.8 / 79.2 | 67.0 / 68.7 / 84.0 / 84.6 | 13635.5 |
| 5, 40 ms | before | base | 120 | 43.5 / 44.8 / 61.0 / 62.1 | 50.4 / 67.2 / 67.8 / 70.2 | — |
| 5, 40 ms | before | paced | 120 | 43.5 / 45.2 / 53.1 / 53.4 | 50.5 / 67.2 / 67.5 / 67.7 | — |
| 5, 40 ms | page | base | 213 | 298.0 / 543.2 / 614.8 / 617.0 | 317.2 / 550.6 / 617.2 / 634.2 | 25797.0 |
| 5, 40 ms | page | paced | 911 | 61.5 / 81.9 / 95.2 / 123.7 | 67.6 / 100.1 / 100.8 / 133.6 | 27272.1 |
| 5, 40 ms | download | base | 393 | 394.6 / 403.2 / 404.5 / 415.1 | 400.5 / 417.5 / 433.8 / 434.0 | 54115.3 |
| 5, 40 ms | download | paced | 1581 | 77.7 / 102.9 / 110.6 / 122.2 | 83.7 / 117.3 / 117.9 / 134.3 | 54340.9 |
| 5, 40 ms | pause | base | 3 | 155.0 / 170.8 / 170.8 / 170.8 | 166.5 / 183.0 / 183.0 / 183.0 | 25679.3 |
| 5, 40 ms | pause | paced | 3 | 171.5 / 194.7 / 194.7 / 194.7 | 182.5 / 216.7 / 216.7 / 216.7 | 25729.2 |
| 2, 60 ms | before | base | 40 | 65.3 / 65.9 / 83.7 / 83.7 | 67.0 / 83.3 / 100.3 / 100.3 | — |
| 2, 60 ms | before | paced | 40 | 65.3 / 68.1 / 75.0 / 75.0 | 67.1 / 83.5 / 88.7 / 88.7 | — |
| 2, 60 ms | page | base | 51 | 1358.3 / 1370.6 / 1619.6 / 1619.6 | 1366.7 / 1398.8 / 1651.2 / 1651.2 | 66356.7 |
| 2, 60 ms | page | paced | 363 | 167.7 / 180.5 / 183.4 / 214.6 | 183.1 / 184.7 / 200.9 / 217.5 | 64069.4 |
| 2, 60 ms | resume | base | 59 | 1036.1 / 1368.3 / 1368.9 / 1368.9 | 1050.1 / 1383.7 / 1383.9 / 1383.9 | 64593.7 |
| 2, 60 ms | resume | paced | 343 | 168.0 / 180.5 / 183.4 / 221.7 | 183.2 / 184.5 / 200.9 / 232.5 | 64224.6 |
| Browser 5, 40 ms | before | base | 40 | 43.8 / 53.2 / 62.0 / 62.0 | 50.4 / 67.5 / 68.5 / 68.5 | — |
| Browser 5, 40 ms | page | base | 94 | 290.2 / 437.9 / 444.4 / 444.4 | 299.8 / 450.4 / 467.2 / 467.2 | 27555.7 |

The first key after a pause still waits behind bytes already sent. The browser check puts the bottleneck
between the hub and the browser after sign-in and warmup. The node connects directly. All browser
connections share one 256 KiB FIFO per direction, with the same chunk size and rate as the node relay.
The node's window measures delivery to the hub. It cannot remove a queue that forms farther along the
path to a phone or another remote browser.

At 5 Mbit/s median display during the page fell from 317.2 to 67.6 ms. Loading took 5.7% longer.
At 2 Mbit/s the paced page still added over 100 ms above idle. For resumed typing at that rate
the median over the last 50 keys was 183.3 ms, down from 1034.5 ms. At 100 Mbit/s and 80 ms,
the page took 1.2% longer and the download 1.5% longer. The first direct comparison showed
an 8.7% increase in page time, above the 3% target.
A back-to-back direct repeat on the same binaries (three more runs each) took 554.8 and
569.4 ms respectively (+2.6%). Across all six direct runs the medians were 575.4 and 588.4 ms
(+2.3%). These short runs vary enough that they do not establish a precise regression size.

Final check without diagnostic logging, one page run on each link, Linux debug build from
`d75a9fa13` with the reviewed change (binary SHA-256 prefix `c501a6872f2f92f9`). On a direct link,
18 keys had median display 17.1 ms, p95 18.2 ms, page 608.4 ms. At 5 Mbit/s and 40 ms,
295 keys had median display 83.0 ms, p95 100.6 ms, page 27453.1 ms.

### Two-hour quiet endurance run (2027-01-01, Linux)

Five fake agents toggling working/idle every 2.5 s (1 mesh message/min, 1 task cycle/2 min, 1 agent restarted/10 min, `nice 19`, `lim.sh`, no windows): `agora-node` RSS rose from 47.3 MB to 79.6 MB at t=70 min and stayed flat through t=120 min (79.9 MB; FDs 75 → 20 after stop). `agora-hub` RSS went 48.6 → 52.3 MB (+3.7 MB total, +0.8 MB in last 50 min; FDs 19, threads 17 flat); `hub.db` grew 0.26 → 1.76 MB (17.9 MB/day, 3.6 MB/agent/day), `-wal` flat at 309 KB, combined CPU 0.012 core.
Real hub on the same machine (started 2026-12-31 23:18, five machines) held 1,193 MB (RSS+swap) at 16:35 and 1,195 MB (962,508 kB RSS + 232,532 kB swap) at 17:51: flat during quiet hours, matching memory kept after peaks rather than a steady leak.

### Card-owned words share IDs in the build (t-19292)

The existing `localeModule` encoding is also used for reach-proxy, device, office, audit, card-design
and flow-setup. Their English and Turkish messages have one ID table and separate value lists.
Their current owner still registers both languages through `addWords` before it draws; no loader
or component split changes. A translation with a different key set keeps the existing raw fallback.
Agent-choice stays raw. `localeBuild.test.ts` parses and formats every selected file in both
languages and compares it with its original Fluent resource, preserving headers and attributes.
Actual embedded size, all other budgets and first-open checks remain release gates.

Measured on WHITE, Node 26.13.0, exact older round-91 web tree
`7685603536d36ddbc4efd30e54142b72dc1d8cdc` (before the later T19180-V3 and T-AGENTLOOK-V1 layers).
Four clean Vite builds, one run each, the same source and settings except the named variant;
reported build-process duration and process maximum RSS, not a whole-machine commit measurement:

| variant | entry gzip | window gzip | session gzip | Office gzip | embedded deflate | duration ms | max RSS KiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| A: baseline Oxc | 193,759 | 729,938 | 923,697 | 189,658 | 1,919,058 | 3,332 | 850,204 |
| B: shared IDs only | 193,756 | 729,934 | 923,690 | 189,317 | 1,916,322 | 3,693 | 959,248 |
| C: Terser only | 194,549 | 732,449 | 926,998 | 189,881 | 1,919,794 | 22,419 | 1,460,212 |
| D: shared IDs and Terser | 194,550 | 732,441 | 926,991 | 189,527 | 1,917,026 | 21,007 | 1,393,468 |

The selected variant is B: 2,736 fewer embedded bytes, 3,678 left below the unchanged 1,920,000 line.
The chunks beside the entry were 13,577 bytes in A/B and 13,578 in C/D. All four passed the five
size checks, all 18 locale-header checks (each resource once) and the 42-runtime-package license
check. These are size/build observations, not browser frame-time or startup measurements.

Terser 5.51.4 was installed only in a private ancestor of the export, with one worker, two safe
compression passes, no property mangling and legal comments retained; project dependency files
were unchanged. Terser was tried: it was larger and about seven times slower here, so it is not
kept as a fallback. The generated JavaScript from C/D is not adopted.

The selected locale test passed 11/11 after giving flow-setup the same `web.ftl` background on
both sides of its formatting comparison: its setup messages reference shared machine labels.
Other files retain their existing resource context; adding web to errors would create duplicate
IDs. Cold first-open checks still use a built client because this encoding plugin runs only in
production builds. Raw receipts: WHITE205 mesh messages m5418, m5420 and m5423.
