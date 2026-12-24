# Does anything grow over time: 0.3.98 beside main (t-14134)

2026-12-24, Linux (blackview). Asked before 0.3.99: does main hold more and more of something the longer it runs, and is it worse than
the version people have now?

**Answer.** Main is no worse than 0.3.98. Open files, threads, child processes and zombies are level in the hub, both nodes, the
terminals' keeper and the agents' mesh bridges. The hub's memory still crept up at the end, in both versions alike. A run with one
allocator pool shows that this is freed memory the hub does not hand back, not data it keeps.

## What ran

The published 0.3.98 and a release build of main c8326003d, side by side, each in a sandbox of its own with the same script: a hub and
two nodes with their own homes, `agora-fake-agent` only. The hub and the first node were never restarted.

A round is one minute of everyday life sped up: six agents start and stop, mail between the machines, a lease, a card, prompts, and a
window of a browser opens an agent and closes. Every third round the second machine loses its link and gets it back; every twelfth its
node restarts. Three agents stay the whole time, waiting for mail. After each round the figures of every process were read from `/proc`.

61 samples of rounds 0 to 60 and one after 5.5 minutes of rest. About 366 agents were started and 6,900 events stored in each version.
No step of a round failed. The run was held six times after round 9, for 2 to 14 minutes, while others measured in a browser, so it took
106 minutes in all.

**What this does not say.** It is an hour of fast use, not days. Not tried: macOS, Windows, real agents, many windows at once, much
terminal output. What landed on main after c8326003d was not in the build.

## Processes

Memory is anonymous PSS in KiB. Files and threads are the same from round 7 to the end, but for one thread of the hub in 0.3.98 and the
second node, which has two or three fewer files and threads while its link is cut.

| | round 0 | 14 | 28 | 42 | 56 | after the rest | files | threads |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| hub, 0.3.98 | 24,272 | 41,696 | 51,540 | 55,620 | 59,280 | 61,032 | 21 | 25, then 26 |
| hub, main | 24,524 | 42,772 | 48,092 | 53,352 | 57,968 | 59,372 | 21 | 26 |
| first node, 0.3.98 | 9,240 | 34,832 | 44,748 | 39,916 | 41,708 | 45,068 | 42 | 38 |
| first node, main | 9,568 | 38,228 | 47,152 | 45,776 | 48,068 | 48,504 | 42 | 38 |
| keeper, 0.3.98 | 1,224 | 1,400 | 1,440 | 1,464 | 1,492 | 1,496 | 10 | 3 |
| keeper, main | 1,236 | 1,404 | 1,448 | 1,476 | 1,496 | 1,504 | 10 | 3 |

- **The nodes** swing with what they give back after agents stop (at most every five minutes, 00bc08ef4). The first node still rose by about
  0.3 MB a round over the second half, less than one swing, so this run cannot say where it levels. The second one starts again from
  about 8 MB at each restart.
- **The keeper** gains about 2 KiB a round and a **mesh bridge** about 4 KiB, in both versions. At this pace a bridge gains 1 MB in some
  250 such rounds. Not looked into.
- **Zombies**: none after round 0.

## The hub's memory

It gained 1,286 KiB a round over the first fifteen rounds of main, then 466, 175 and, over the last fifteen, 333. For 0.3.98: 1,171, 653,
350 and 329. So it slowed down and had not levelled. Shorter runs of main found where it comes from, with rounds of 7 to 9 seconds:

| What a round does | rounds | hub at the start | at the end |
| --- | ---: | ---: | ---: |
| eight agents and two windows | 50 | 24,580 | 52,420, still rising |
| the same, one allocator pool (`MALLOC_ARENA_MAX=1`) | 50 | 18,456 | 18,772, level from round 10 |
| eight agents and two windows, once more | 36 | 24,844 | 43,992, still rising |
| the same, unused pages returned every 45 s (`malloc_trim`) | 36 | 25,224 | 34,760, still rising |
| five windows only | 20 | 26,012 | 43,588, nearly level from round 12 |
| five windows only, one allocator pool | 20 | 18,228 | 18,676, level from round 6 |
| eight agents only | 20 | 25,228 | 26,444 |

With one pool the hub stays within 0.4 MB while it stores 4,400 events. So what it really holds does not grow; the rest is memory it
has freed, kept in glibc's pools, of which each thread may use another one. Most of it comes from opening windows. Returning unused
pages, as the node does, helps only in part.

No fix was made. Fewer pools for the hub would very likely cure it, but threads would then wait for each other more often on the way
of terminal output, so a benchmark came first.

### Fewer pools, measured: no cap

Linux, the main machine kept still on 2026-12-24 from 11:15 to 11:31, load average 3 to 8 from the measurement itself. The hub ran with
glibc's default pools, with two and with one (`MALLOC_ARENA_MAX`), and the order changed from round to round. Each cell lists the
rounds.

`scripts/perf-hub-fanout.mjs`, 0.3.98, one machine, 50 windows, 5,200 board events a second, the hub on two cores. No window was dropped:

| Cards | Pools | Peak memory, MiB | Delay p95, ms | Delay p99, ms |
| ---: | --- | --- | --- | --- |
| 2,000 | default | 60, 60, 60 | 142, 82, 89 | 236, 198, 213 |
| | two | 48, 57, 56 | 132, 185, 150 | 309, 404, 274 |
| | one | 44, 47, 45 | 107, 108, 83 | 259, 222, 182 |
| 4,095 | default | 81, 81, 81 | 171, 77, 83 | 277, 214, 218 |
| | two | 67, 77, 68 | 100, 79, 124 | 235, 217, 263 |
| | one | 67, 72, 73 | 95, 67, 81 | 220, 189, 250 |

`crates/agora-hub/tests/terminal_fanout.rs`, release, its heaviest row (16 terminals, 25 windows and a slow one, 53 MB/s), from a key to
its echo, in ms. The lighter rows showed no clear difference:

| Pools | At every window, p95 | At every window, p99 | At the typing window, worst |
| --- | --- | --- | --- |
| default | 0.67, 0.71, 0.68, 0.68, 1.13 | 0.88, 0.95, 1.80, 0.91, 2.15 | 11, 6, 7, 6, 9 |
| two | 0.69, 1.08, 0.67, 0.73, 0.68 | 2.14, 1.98, 0.85, 1.00, 0.93 | 12, 12, 13, 6, 12 |
| one | 0.69, 1.45, 1.47, 0.74, 0.75 | 1.09, 3.55, 8.98, 1.72, 1.78 | 10, 20, 26, 8, 18 |

One pool saves the most, but under the heaviest output its p99 went past the 5 ms budget in one round of five and its slowest keys took
about twice as long. Two pools showed no cost with terminals, but the board's p99 at 2,000 cards was above the default's in all three
rounds; three rounds cannot say whether that is real. The peak falls by 4 to 16 MiB. Input goes before memory, so the hub keeps the
default. Not measured: how the memory creeps over an hour with two pools.

## Files

Each node's home gains 7 files a round, the same in both versions, one set for each kind of agent the script starts:

| What stays | Files a round | Why |
| --- | ---: | --- |
| locks in `m/` | 3 | one empty file for each agent, by design |
| sockets in `r/` | 2 | the test's own |
| transcripts | 1 | one for each ended chat agent; kept by age and size |
| `worktrees/.sessions/<name>/` | 1 | the mesh settings of an agent started in the project's folder; nothing removes them (follow-ups) |

`hub.db` gains about 19 KB a round, for 110 events, as its history is kept. Inboxes and session records grow with the mail and the agents.
The temporary folder is level from round 7.
