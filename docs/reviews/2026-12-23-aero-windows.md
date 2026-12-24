# AERO, a Windows laptop: first figures, and what an idle node spends (2026-12-23)

A first record of a second Windows machine beside WHITE, and an answer to "what burns the idle CPU" (F517980). Nothing was changed in the code.

**Machine.** Intel i9-11980HK (8 cores, 16 threads), a laptop on mains power, power plan "Smartmanager Balanced", Windows 11 Pro 26300, about
270 processes. Load 4 to 19 % before and after the runs. The person's own Agora and this agent's session kept running.

**What was measured.** The signed 0.3.97 program in scratch homes on loopback, headless Chrome where a page is named, and a release
`agora-bench` built from `663a6c014` plus the uncommitted t-14037 and t-14038 (neither touches a path measured here).

## In process: `agora-bench footprint --terminals 10`, 5 runs

| Row | AERO | Budget | WHITE, 0.3.86 |
| --- | --- | --- | --- |
| Node cold start, warm machine | 130 to 152 ms, median 145 | ≤ 200 ms: met | 111 to 204 ms, median 140 |
| Key → echo, p95 | **19.1 to 20.0 ms** | ≤ 16 ms: **missed in all 5** | 9.03 to 9.37 ms |
| Node base memory | 16.9 to 17.2 MB, 30.1 in the first run | ≤ 50 MB: met | |
| Memory per idle / busy terminal | 2.1 to 2.2 / 4.1 to 4.2 MB | ≤ 10 MB: met | |
| Idle CPU, 10 terminals | 0.31 to 0.93 % | ≤ 1 %: met | |

The idle figure here is a short sample of a supervisor alone. The real node is below.

## Through the program, as a person meets it

Median / worst of 5 rounds unless said.

| What | Result | Read it as |
| --- | --- | --- |
| `agora --ui none`, new home, until `agora status` says connected | 2.30 / 2.37 s | hub and node with the command's own checks, not the 200 ms budget. Not a first start after a boot |
| The same, second start in that home | 2.29 / 2.73 s | |
| Key → changed text in the page, through the hub (5 × 200 keys, none lost) | p50 28.5, p95 32.0 / 32.4, longest 34.7 ms | includes TLS, hub and drawing. The 16 ms budget is for the direct path |
| The same beside a terminal that prints without end, not on screen | p50 28.4, p95 30.4 / 30.8, longest 82.4 ms | |
| 50 MB through one terminal (`cat`) | 6.04 / 6.27 s, 8.3 MB/s; node 31.3 → at most 41.9 MiB | `cat` itself may be the limit |
| Hub killed and started, until a typed line shows (10 times) | 2.52 / 2.58 s; three of ten 0.67 to 1.08 s | includes the hub's start. The 2 s budget is for a network flap |

## What an idle node spends

Ten stacks side by side, each with its own home, 20 s to settle, then two windows of 60 s, no page open. CPU is a percentage of one logical CPU.
The other columns are millions of cycles a second by thread name (`QueryThreadCycleTime`), the mean of both windows. About 32 of them are 1 %.
"Shell" is the built-in plain terminal. "Other" starts the same `sh` under a kind of another name, so only what Agora does with it differs.

| Terminals | Hub | CPU %, two windows | All | `agora-supervise` | `agora-git` | Rest |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| 0 | no | 0.52, 0.44 | 11.4 | 3.5 | 0.6 | 7.3 |
| 1 shell | no | 1.17, 1.33 | 42.0 | 21.4 | 11.0 | 9.6 |
| 4 shells | no | 1.43, 1.27 | 43.8 | 23.9 | 10.1 | 9.8 |
| 8 shells | no | 2.05, 2.19 | 69.0 | 47.2 | 11.2 | 10.6 |
| 16 shells | no | 1.82, 1.56 | 66.8 | 45.6 | 9.5 | 11.7 |
| 1 other | no | 0.75, 0.78 | 22.2 | 5.5 | 8.1 | 8.6 |
| 8 other | no | 0.91, 0.81 | 27.1 | 7.6 | 9.2 | 10.3 |
| 8 fake agents | no | 0.83, 0.70 | 26.3 | 7.2 | 8.8 | 10.3 |
| 0 | yes | 0.75, 0.49 | 17.9 | 3.7 | under 0.6 | 13.6 |
| 8 shells | yes | 2.31, 2.26 | 74.3 | 46.2 | 10.6 | 17.5 |

An earlier run the same day gave 2.72 % (worst 3.03) for 8 shells with a hub, over five windows of 120 s.

**1. Quiet plain terminals are looked at as if they were busy: 16 to 40 of the 42 to 74.** To notice an agent typed into a plain terminal
(ADR-0094), the node reads the machine's process list, every 2 s while the terminal is watched or not idle and every 10 s otherwise
(`supervisor/lifecycle.rs`). The 10 s step was never reached, on any system, for two reasons, each enough: the node took every terminal as
watched (nothing ever told it otherwise), and a quiet `sh` stays `unknown`, which counted as not idle. *The first version of this page named only the second.* One such list, timed alone on this machine, costs a median of 26
million cycles, 32 with reading it (10 ms), so one every 2 s is 13 to 16 a second. One shell adds 16.

**2. It comes in steps, not per terminal.** A list is shared for 1 s, but each terminal has its own 2 s clock from its start. Shells started within
a second share one list. Eight started over several seconds need more than one in each 2 s. After that more shells add nothing. This follows from
the code and fits the figures; the lists were not counted.

**3. The Git watch is a fixed part, about 10, from the first agent on.** It is the same for 1 and 16 terminals in one folder. The time of the `git`
programs it starts is not in these figures.

**4. The hub's link costs about 5 to 6** (`agora-uplink` 4.7, the rest its runtime), the same with 0 and 8 terminals.

**5. Without point 1 the node would be inside the budget here:** 8 terminals of another kind take 0.8 to 0.9 % without a hub.

WHITE's figures (t-13076) are for scripted fake agents of a kind of their own (agent-170 checked the scripts). Point 1 is not in them, and the 1.9 to
2.3 % there have another cause.

## After t-14068

Plain terminals are looked at in one tick, and a quiet one that nobody watches every 10 s. The signed 0.3.97 against a release build of `663a6c014` with the
change, side by side, the same way as above:

| Terminals | Hub | CPU %, before → after (means) | All, before → after | `agora-supervise`, before → after |
| --- | --- | --- | ---: | ---: |
| 1 shell | no | 1.49 → 0.68 | 43.2 → 24.6 | 25.5 → 9.9 |
| 8 shells | no | 2.01 → 0.81 | 68.7 → 28.2 | 48.6 → 12.4 |
| 16 shells | no | 2.10 → 0.91 | 71.5 → 31.9 | 49.5 → 13.9 |
| 8 other | no | 0.70 → 0.71 | 26.7 → 21.0 | 7.9 → 7.6 |
| 8 shells | yes | 2.12 → 1.12 | 69.9 → 35.5 | 43.4 → 12.1 |

The change is the `agora-supervise` column. "8 other" is the control: the change does not touch it. What else falls there comes from other commits between the
two builds (t-13912 and t-13917 among them). **With a hub, 8 quiet shells are still just over the 1 % budget.** The Git watch and the supervision loop are now
the largest parts. Shells shown in an open window are looked at every 2 s as before, all in one tick; that case was counted in a test, not measured.

## The Git watch: by folder, not by agent

The same way, the build with t-14068, terminals of the "other" kind, no hub. The runs of `git` were counted in a second pass of 60 s
(`GIT_TRACE2_EVENT`). Their time is wall time from start to end, not CPU, and is not part of the node's figures.

| Agents and folders | CPU %, mean | All | `agora-git` | `git` runs in 60 s | Their own time in 60 s |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 agent, a folder without Git | 0.40 | 11.7 | 0.6 | 0 | 0 |
| 1 agent, a small folder | 0.53 | 20.4 | 8.5 | 22 | 0.7 s |
| 8 agents in that one folder | 0.85 | 23.7 | 8.4 | 22 | 0.8 s |
| **8 agents in 8 folders** | **1.97** | 65.8 | **49.7** | 165 | 5.1 s |
| 1 agent, a copy of this repository | 0.68 | 23.6 | 10.8 | 24 | 1.1 s |
| 1 agent, a small folder with a new file | 0.86 | 23.3 | 10.8 | 36 | 1.2 s |

- **The cost follows the number of folders.** Each is read every 5 s with two runs of `git` (`config`, then `status`), three when something changed (`diff`).
  More agents in one folder add nothing, and the size of the folder adds little.
- One run costs the node about 18 to 23 million cycles, mostly for starting a program, it seems (the thread does little else), and the `git` program's own
  work comes on top.
- So an agent in a worktree or project of its own each is the case that goes over the budget on Windows, with or without plain terminals.
- WHITE's agents (t-13076) shared one folder, so this fixed part is in its figures once and does not explain why they grow from 1 to 14 agents.

### After t-14105

A folder whose agents all rest is read every 15 s instead of 5. The same way, eight quiet agents of the "other" kind, no hub, a build without and one
with the change side by side, two passes of 60 s:

| Folders | CPU %, before → after (both passes) | All, before → after | `agora-git`, before → after |
| --- | --- | ---: | ---: |
| **8 agents in 8 folders** | 1.85, 1.92 → 1.67, 1.12 | 71.1 → 41.2 | 47.3 → 19.1 |
| 8 agents in one folder | 1.30, 1.01 → 0.86, 0.99 | 34.6 → 27.4 | 11.1 → 4.0 |

- The `agora-git` column is the change. The CPU column is rough: its two passes differ by a third. **Eight folders are still over the 1 % budget** here.
- A file written by another program beside a resting agent (40 edits at random times): seen after 4.2 s before and 11.4 s after (median), 6.2 s
  and 16.9 s at the longest.
- macOS, measured by agent-36 with eight folders of 200 files: `git` starts 192 → 64 a minute, `git` and the node together about 2.9 % → 1.4 % of
  one core.
- Not measured: a real agent, and a window that is open.

## Key → echo: the console, not Agora

The console alone (ConPTY and `cmd`, `conpty_echo_latency`, no Agora in between), with a fixed pause between an echo and the next key:

| Pause | 0 ms | 5 ms | 10 ms | 16 ms | 20 ms | 25 ms | 30 ms | 40 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| p50 | 16.0 | 10.8 | 5.8 | 0.15 | 0.18 | 0.16 | 0.16 | 0.14 |
| p95 | 19.4 to 19.6 | 14.0 | 9.5 | 15.2 | 3.1 | 0.28 | 0.31 | 0.26 |

After it has drawn, the console holds the next drawing back for about 16 ms. `agora-bench footprint` types each key right after the last echo, so it
always meets that wait: 18.7 to 20.0 ms through the node against 19.4 to 19.6 without it. No part of it that could be measured is Agora's. A person types with
far longer pauses. Why WHITE does not show the wait (p95 9 ms) is not known. A 1 ms timer in the process changes nothing.

For the budget this means: on such a machine the row measures the console.

**Added 2026-12-24.** This page first said that a pause of 40 ms between keys would be enough to measure Agora. It is not: the benchmark's terminals
run Git's `sh`, and that shell takes its own time for an echo on Windows. 40 ms between an echo and the next key, p95 of 2 to 4 runs:

| | console alone | through the node |
| --- | ---: | ---: |
| `sh` | 12.7 to 15.2 ms (p50 8) | 12.0 to 14.6 ms |
| `cmd` | 0.35 ms | 0.40 to 0.42 ms |

So `footprint` now has a second echo row, with the pause and in `cmd` on Windows; that one is judged against the 16 ms.

## Not measured

- **A keeper.** A scratch node started by this agent has none, presumably because the agent runs inside a job of Agora's that a child may
  not leave. So the terminals here lived in the node. On the person's own node (one agent of Claude Code, a keeper, 40 s, counters read only) the whole
  took 58, `agora-supervise` 12 to 17, `agora-git` 13 to 19; the keeper 3.
- The start after a boot, the supervisors, a window that is open, and battery power.
- A change that proves point 1. It rests on the comparison of kinds, the code and the timed list.
