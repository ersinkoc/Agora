# A long session on Linux, the node, hub and terminal keeper

This is the service side of the [window run](2026-12-22-window-long-session.md).
The unit of work is a round, not a calendar day. A 24-hour expiry does not
happen sixty times in an hour.

## What ran

On blackview, release binaries and web assets built from 8dde7e609. One private
home, a Git fixture, a supervised node, a hub on loopback and an idle fake
terminal that keeps the same keeper alive throughout. No installed service was
restarted. The fixture uses the browser harness, the fake agent's mesh relay,
a loopback HTML server and a PTY for the terminal client.

Each round starts two shell fixtures, a pipes adapter in its own worktree,
a confined terminal and the preview server. One shell sends mail, asks the
other a question and gets an answer, then submits a printf job and checks
its exit status. A terminal client connects and leaves. Two tabs open the
terminal at 1440 and 390 pixels and close. A phone view lists two changes and
reads the new line from a file. The preview has to show its marker before
Close and Dismiss. A loopback relay drops the node link for 1.5 seconds, the
local agent list must still answer and the node must reconnect. The hub itself
stays up so a restart cannot hide growth. Stop all five and require the
workspace cleaner to remove the one managed worktree.

Sample after the pause. Use /proc for proportional set size (PSS), descriptor
targets, thread and direct child counts. Check all three process IDs throughout.
Count files and bytes without following symlinks. Count SQLite events and
used pages separately from the database, shared memory and write-ahead log
on disk. Read SQLite in read-only mode. The scratch temporary folder includes
the Chromium profile. The fake relay's sockets under r belong to the test.
The opening table is tested separately with synthetic addresses. No failed sign-ins were sent.

## Two ways of leaving a preview

In a three-round pilot, dismissing the suggestion left one more listening
socket per round on the hub (6 to 9). Dismiss hides the suggestion. Close
ends the forward. In a separate five-round pilot with Close, the hub held
six sockets throughout. The node preview tests checked eight places, reuse
after Close, the default eight hours, expiry and shutdown.

## Bounds checked separately

The clock and small-budget tests exercise rules an hour cannot demonstrate.

| Component | Check that passed |
| --- | --- |
| Node event buffer | Acknowledgement reclaims records. A small byte cap drops the oldest and marks an old resume stale. |
| Ledger | Age beyond 14 days and the 512 entry limit, with ended entries first. |
| Transcript | Rotation preserves a complete line at the boundary. Age starts at end and sessions still offered for resume survive. |
| Job logs | With a 1,300 byte test budget, three 600 byte logs lose the oldest. A 25-hour-old completed log goes and a running job's stays. |
| Service log | A file over 5 MiB rotates to one backup on startup. This check gives no live size bound. |
| Directory nonces | 1,000 distinct successive expiry times leave at most 256 ended entries. |
| Hub opening table | Two synthetic addresses fill a two-place table. After the signed-in entry expires the next new address fits. |
| Hub preview | A full ticket table releases the port. Sign-out, session end and device removal end the affected WebSocket. |

The hub's events and the node's outgoing buffer have different lifetimes.
[Hub replication](../design/hub-replication.md) describes the retained event history.

## Mixed rounds

The planned 60-round run stopped at the agreed checkpoint, after 20 one-minute
rounds. The node kept growing in the second ten. Each row uses the same PID
before and after 100 starts and stops. A final pause follows the last sample.
All memory columns are in KiB. PSS apportions shared pages between processes.

| Process | PSS start | PSS 10 | PSS 20 | Anonymous start → 20 | File start → 20 | FDs 1 → 20 | Threads 1 → 20 | Children 1 → 20 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Node | 26,348 | 58,565 | 78,756 | 9,796 → 61,156 | 16,552 → 17,600 | 26 → 26 | 34 → 36 | 1 → 1 |
| Hub | 33,034 | 45,568 | 47,308 | 20,264 → 34,172 | 12,770 → 13,136 | 18 → 18 | 23 → 23 | 0 → 0 |
| Keeper | 2,964 | 3,269 | 3,260 | 1,312 → 1,444 | 1,652 → 1,816 | 8 → 8 | 1 → 1 | 1 → 1 |

The node gained 20,252 KiB of anonymous PSS from round 10 to 20. Linux
reported 3,028 KiB for the mapping named `[heap]` throughout. That name
excludes other memory used by malloc. Anonymous pages in mappings starting
at a multiple of 64 MiB rose from 25,536 KiB during round six to 56,392 KiB
after round 20. These are pages in memory. The counters alone cannot tell
whether a program still uses them.

After the extra pause, PSS was 78,770, 47,343 and 3,258 KiB respectively.
Idle descriptor types matched after rounds 1 and 20. All three had two
eventpoll descriptors and one eventfd. The node also had 12 files, eight
sockets, two pipe ends and a pidfd. The hub had nine files and six sockets.
The keeper had five files, two sockets and a pidfd.

| Storage | Start | Round 20 | Meaning |
| --- | ---: | ---: | --- |
| Hub events | 16 | 1,508 | Stored history |
| SQLite used bytes | 253,952 | 593,920 | Excludes WAL and free pages |
| Whole hub folder, bytes | 775,627 | 1,371,520 | Includes WAL |
| Node home entries | 53 | 337 | Counts non-directories including sockets |
| Node home, bytes | 8,431 | 188,662 | Includes the groups below |
| Session records, bytes | 1,117 | 109,867 | Five agents added per round |
| Inboxes, bytes | 9 | 54,592 | Includes mail to stopped agents |
| Outgoing event buffer, bytes | 1,442 | 1,999 | Reached 63,147 before reclaiming space |
| Hub and node logs, bytes | 1,310 | 6,321 | Captured outside home |
| Private temporary entries | 132 | 134 | Browser profile included |
| Private temporary bytes | 1,017,638 | 5,176,327 | Flat over the second half |

Fourteen new entries per round after the first. Six are socket names and
locks from three fake relays. Five are empty listener locks in `m` that
remain after the agent sockets close. Two are per-session MCP configuration
files for the shell fixtures. The last is one job log. The listener lock
survives by design. A stopped agent can resume. Cleaning the managed
worktree does not clean those separate session folders.

## The allocator comparison

Repeat the 20 one-minute rounds with a new home, setting
`MALLOC_ARENA_MAX=1` on the supervised node side only. Verify it reached the
test node. Leave the hub unchanged. Both runs completed with zero page errors.

| Anonymous PSS in KiB | Start | Round 10 | Round 20 | After pause | Change 10 to 20 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Node, default | 9,796 | 40,904 | 61,156 | 61,160 | +20,252 |
| Node, one arena | 6,888 | 13,680 | 14,672 | 14,672 | +992 |
| Hub, first run | 20,264 | 32,448 | 34,172 | 34,212 | +1,724 |
| Hub, second run | 20,396 | 32,972 | 35,196 | 35,276 | +2,224 |
| Keeper, first run | 1,312 | 1,436 | 1,444 | 1,444 | +8 |
| Keeper, second run | 1,312 | 1,420 | 1,428 | 1,428 | +8 |

With one arena the last ten rounds added 95% less anonymous PSS to the
node. The second-half slope fell from 2,104 to 100 KiB per round. That
makes allocator behavior a major factor. It leaves a smaller increase to
explain. Resident pages alone cannot separate live data from allocator
slack, and this run did not measure contention under concurrent terminal
input. No service setting changed.

## Short action runs

Ten rounds per fresh stack, no idle minute. Allow at least three seconds
after each action, then a ten-second pause at the end. A separate observer
sampled the node task directory every 5 ms, so thread counts are lower
bounds. A thread can start and finish between two samples. Some checks ran
beside a release build in a separate target. These are memory comparisons
only. TUI and window runs keep their target agent alive between visits.

| Action | Node anonymous KiB 0 → 10 | Node slope 5 to 10, KiB/round | Hub slope 5 to 10 | Observed node thread starts |
| --- | ---: | ---: | ---: | ---: |
| Idle | 9,828 → 10,080 | 1 | 0 | 9 |
| Shell start and stop | 9,996 → 17,868 | 289 | 10 | 80 |
| Terminal without shell relay | 9,804 → 17,748 | 280 | 10 | 43 over last six rounds |
| Confined terminal | 9,536 → 15,436 | 180 | 9 | 63 |
| Pipes and worktree | 9,336 → 11,828 | 20 | 11 | 100 |
| File and changes | 11,736 → 10,572 | 31 | 1 | 110 |
| Two window sizes | 11,464 → 12,380 | 22 | 287 | 93 |
| Terminal client | 11,696 → 11,972 | 1 | 0 | 1 sampled |
| Node reconnect | 11,820 → 12,412 | 33 | 7 | 55 |
| Mail, ask and job | 14,184 → 14,884 | 38 | 9 | 58 |
| Mail and ask | 13,540 → 14,004 | 23 | 7 | 31 |
| Loopback server with preview (fixed web) | 11,952 → 16,724 | 72 | 16 | 165 |
| Loopback server without preview | 9,320 → 10,416 | 23 | 11 | 74 |

Thread count alone predicts little. File views started more threads than
shells yet left much less memory. Among 80 observed thread starts in the
shell run, 43 were control connections. Other names included terminal,
held PTY and mesh threads. Opening a pair of windows put more pressure on
the hub than any agent start in this set.

Two isolated preview batches hit F518840 on their first Open. The window
said the preview had ended. A private web build with the fix completed ten
rounds, six with a 404 and then a 200 on announcement, four with a 200 on
the first request. The first repeated ask script answered the first question
in the inbox again. The corrected run matches the round's question. Only
complete runs appear above.

Repeat the largest node slope with one arena and 60 shell starts. Anonymous
PSS rose from 6,940 KiB to 7,872 at round 30 and 8,264 at round 60. It was
still 8,264 after another 65 seconds. The remaining slope (12 KiB/round in
the second half) includes one more stopped session per round. It had not
flattened completely.

## Throughput

Three interleaved runs per setting. One release node terminal flooding for
five seconds on CPUs 2, 4, 6 and 8 (`agora-bench run --secs 5 node-terminal-throughput`).
Then [hub fan-out](../../scripts/perf-hub-fanout.mjs) row 2 on CPUs 2 and 4,
one producer on 6, readers on 8, 10 and 0, harness on 7. The hub receives
78,000 events for 50 windows. Only the binary under test gets the allocator
setting. All 12 runs ended with all 50 windows in agreement and no drops.

| Arenas | Terminal MB/s | Hub events/s | Hub CPU s | Hub peak RSS MiB | Window p95 ms (range) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Default | 83.37 | 5,193 | 7.41 | 62.1 | 62.4 (61.5–623.1) |
| 1 | 86.00 | 5,193 | 7.37 | 48.4 | 63.9 (62.2–434.3) |
| 2 | 84.79 | 5,193 | 7.40 | 49.1 | 63.1 (60.0–75.3) |
| 4 | 86.88 | 5,193 | 7.39 | 58.7 | 62.8 (62.1–3,372) |

Values are medians. The three high delays were consecutive runs 10, 11 and
12 (4, 1, default). Hub processing time rose to 12.54, 6.01 and 6.84 s,
from 5.18–5.64 in runs 1–9. Run 10 applied only 4,407 events/s.

## Short mixed comparison

Four fresh homes, ten rounds each, 20 s minimum per round, 15 s final
cooldown, the web fix for F518840 in all four. Run order 2, 4, default,
1. Other builds and web tests ran beside parts of this series. Compare
memory, not elapsed times. The hub was unchanged. All 40 rounds passed,
including two early preview refusals that recovered on announcement.

| Node arenas | Anonymous PSS at start, KiB | Round 5 | Round 10 | After pause | Slope 5 to 10, KiB/round |
| --- | ---: | ---: | ---: | ---: | ---: |
| Default | 11,400 | 39,944 | 52,392 | 52,392 | 2,337 |
| 1 | 6,924 | 13,120 | 13,688 | 13,688 | 109 |
| 2 | 8,136 | 17,692 | 17,528 | 17,528 | −304 |
| 4 | 7,152 | 21,532 | 25,196 | 25,196 | 860 |

Slopes use least squares over all samples in the interval. Five rounds
are too few to predict a steady state.

### Repeat with the order changed

All 50 windows agreed in all 12 additional runs, with no drops.

| Arenas | Terminal MB/s | Hub events/s | Hub CPU s | Hub peak RSS MiB | Window p95 ms (range) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Default | 81.35 | 5,188 | 7.99 | 61.8 | 103.9 (64.7–6426) |
| 1 | 71.67 | 5,193 | 8.46 | 47.5 | 1922 (758.3–2637) |
| 2 | 79.36 | 5,192 | 7.86 | 49.4 | 554.2 (426.8–1238) |
| 4 | 79.00 | 4,943 | 8.03 | 58.7 | 1098 (578.8–5154) |

Other CPUs were 7–15% busy during the first series and 10–34% during
the second, by the harness's samples per run. In the repeat even the
default had a run at 3,669 events/s with a p95 of 6,426 ms. No setting
established a latency gain. A comparison on a quieter machine is needed
before changing the allocator for every service process.

## Scope of the evidence

This is a Linux glibc measurement. Neither the Windows idle-cycle counts
nor the browser heap samples measure a node's memory over repeated starts.
I found no comparable start/stop memory series on Windows or macOS.
The sign-in table test covers capacity and expiry with simulated addresses.
No real accounts, failed login traffic or installed services were involved.

### Paired latency check

A final hub-only run put the two-arena pair between two defaults, with both
Cargo slots empty. There were no drops and all 50 windows agreed in each run.

| Run | Arenas | Events/s | Peak RSS MiB | Window p95 ms | Other CPUs busy |
| --- | --- | ---: | ---: | ---: | ---: |
| 1 | Default | 5,192 | 60.5 | 68.6 | 13% |
| 2 | 2 | 5,193 | 47.9 | 177.1 | 50% |
| 3 | 2 | 5,193 | 49.3 | 96.8 | 21.8% |
| 4 | Default | 5,187 | 61.4 | 78.0 | 29% |

The two-arena runs used less memory and had higher p95 delays. Other
load varied. These runs cannot attribute the delay to the allocator,
and do not establish that the latency budget would hold unchanged.

## Returning free pages at rest

The diagnostic build on 8dde7e609 adds a private worker in the node.
After rounds 5 and 10 the driver waits until all five agents have stopped,
takes a sample, asks that worker to call `malloc_trim(0)`, waits for the
acknowledgement and samples again. Another fresh stack runs the same build
and acknowledges without trimming. No call runs on an input thread. Both
stacks use the default allocator, the preview fix, a minimum round of 18 s
and a final 15 s pause. All 20 rounds passed.

| Action | Round | Anonymous KiB before | After | Returned | Call time |
| --- | ---: | ---: | ---: | ---: | ---: |
| Trim | 5 | 39,752 | 28,156 | 11,596 | 2,004 µs |
| Trim | 10 | 46,368 | 29,152 | 17,216 | 2,048 µs |
| Acknowledge only | 5 | 34,976 | 34,976 | 0 | — |
| Acknowledge only | 10 | 49,432 | 49,432 | 0 | — |

After the pause the node had 29,164 KiB of anonymous PSS with the two
trims and 49,432 KiB without them. The immediate differences show free
pages the allocator could return. They do not measure how many bytes the
program still owns. Two calls while idle cannot bound contention with
active input. The experiment does not change installed services.

## Busy terminal during memory reclamation, 2026-12-23

An offline node on blackview ran 39 quiet terminals and one continuous
request and reply loop through `terminal attach`. The client sent the next
number immediately after receiving the previous numbered line. Times below
include input, the terminal program, output and client scheduling. Every
round added a temporary terminal, verified 41 running, stopped it and verified
40. After 30 s at 40 the same diagnostic worker alternated between a control
acknowledgement and a call to `malloc_trim(0)`. This tests the operation more
often than the five-minute minimum. No service settings changed.

Each cell in the four gap columns is the longest interval between delivered
lines, in ms. The full round starts when 40 remain and ends one second after
acknowledgement. The short window starts 50 ms before the request and ends
200 ms after it. The diagnostic worker checks for requests every 100 ms.

| Pair | Control | Trim | Control near request | Trim near request | Trim call (µs) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 8.332 | 4.677 | 1.128 | 1.326 | 545 |
| 2 | 4.311 | 13.315 | 0.761 | 0.940 | 238 |
| 3 | 6.701 | 3.894 | 0.675 | 1.969 | 294 |
| 4 | 3.800 | 10.392 | 1.181 | 1.593 | 556 |
| 5 | 4.039 | 3.502 | 0.190 | 1.084 | 267 |
| 6 | 4.889 | 3.162 | 2.603 | 0.268 | 336 |
| 7 | 3.784 | 3.818 | 1.110 | 3.535 | 368 |
| 8 | 3.113 | 3.869 | 1.073 | 2.097 | 367 |
| 9 | 4.121 | 3.701 | 2.001 | 0.168 | 393 |
| 10 | 3.465 | 8.087 | 0.608 | 1.814 | 468 |

The attached client received 8,230,273 numbered replies including startup and
the intervals between rounds. Median full-round maxima were 4.080 ms for
control and 3.881 ms for trim. The 13.315 ms maximum occurred outside the
request window. Within that window, the corresponding medians were 1.092 and
1.460 ms. The longest gap in a trim window ended 94 ms after acknowledgement.
These windows include scheduling effects and measure more than the call itself.
The ten calls took 238–556 µs. No clear visible interruption, some wider tails,
no claim of equality.
