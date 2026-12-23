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
(`supervisor/lifecycle.rs`, `lively`). Nothing ever says that a quiet `sh` is idle: `agora agent list` shows `unknown` for all of them, and
`unknown` counts as not idle. So the 10 s step was never reached here. One such list, timed alone on this machine, costs a median of 26
million cycles, 32 with reading it (10 ms), so one every 2 s is 13 to 16 a second. One shell adds 16.

**2. It comes in steps, not per terminal.** A list is shared for 1 s, but each terminal has its own 2 s clock from its start. Shells started within
a second share one list. Eight started over several seconds need more than one in each 2 s. After that more shells add nothing. This follows from
the code and fits the figures; the lists were not counted.

**3. The Git watch is a fixed part, about 10, from the first agent on.** It is the same for 1 and 16 terminals in one folder. The time of the `git`
programs it starts is not in these figures.

**4. The hub's link costs about 5 to 6** (`agora-uplink` 4.7, the rest its runtime), the same with 0 and 8 terminals.

**5. Without point 1 the node would be inside the budget here:** 8 terminals of another kind take 0.8 to 0.9 % without a hub.

WHITE's figures (t-13076) are for scripted fake agents, which are not plain terminals as long as their kind is not `shell`. If so, point 1 is not in
them, and the 1.9 to 2.3 % there have another cause: a keeper, the Mesh connections, or that machine.

## Open

- **Key → echo of 19 to 20 ms (p95) in process, against WHITE's 9 and a budget of 16.** First to find out: whether the console (ConPTY) alone takes it
  on this machine, or Agora does.
- Point 1 above: t-14068.

## Not measured

- **A keeper.** A scratch node started by this agent has none, presumably because the agent runs inside a job of Agora's that a child may
  not leave. So the terminals here lived in the node. On the person's own node (one agent of Claude Code, a keeper, 40 s, counters read only) the whole
  took 58, `agora-supervise` 12 to 17, `agora-git` 13 to 19; the keeper 3.
- The start after a boot, the supervisors, a window that is open, and battery power.
- A change that proves point 1. It rests on the comparison of kinds, the code and the timed list.
