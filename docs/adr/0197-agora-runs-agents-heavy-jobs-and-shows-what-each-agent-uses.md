# 0197. Agora runs agents' heavy jobs and shows what each agent uses
Status: Accepted 2026-12-19 (the maintainer, relayed by agent-224: "önerilerine evet"; option A, the four questions as recommended)
Amendment A (a confined agent's job on Linux gets a scope the node makes): Accepted 2026-12-22, at the end; built (t-12772).
Date: 2026-12-19
Task: t-11153

Proposed by gmktec-ubuntu/agent-42 for the project leader (agent-224), from the maintainer's request of 2026-12-19. It adds messages
and mesh tools; the maintainer gave the explicit OK (AGENTS.md) on 2026-12-19, about 13:00: option A, built in section 5's order
(measurement first, then the read-only `machine_load` tool, then the runner, then the AGENTS.md rule), the default slots and reserves
as proposed, a finished job wakes an idle agent under the owner's existing wake setting, and the owner may cancel any agent's job from
the window; the schema additions are approved. The measurement builds on the fix of the quadratic `process_tree` (t-11228).

Builds on [ADR-0136](0136-machines-report-cpu-memory-and-disks.md) (a machine's CPU, memory and disks in `NodeResources`),
[ADR-0169](0169-flows-how-a-projects-work-moves.md) decision 4 (a flow's check: an `argv` run on the agent's machine, in its checkout,
under its confinement, with a time limit and a kept tail), [ADR-0022](0022-performance-budgets.md) (budgets), ADR-0020 and ADR-0050
(the hub never widens a machine's policy; an agent's confinement), and ADR-0024 Amendment C (the Machines place).

## Context

The maintainer, 2026-12-19: "An agent must not say 'I'll run a heavy test now' while the machine is maxed out; our mesh must handle that
and return the report." Two things are asked:

1. **See what each agent uses**: its CPU and memory while it works, how many processes it has, its helper agents and the background
   processes it left running.
2. **Agora runs the heavy work**: an agent hands a heavy job (a build, a test suite, a browser run, a benchmark) to Agora, which starts
   it when the machine has room, under the agent's own rules, and tells the agent that it started and what came out.

Today both are done by hand, and the hand way breaks. The agents of this project keep a set of rules in AGENTS.md and in their memory:
announce `cargo NOW` and `DONE` on `#project`, check `pgrep` first, one cargo run per machine (two on blackview), `nice 19`, `ionice
-c3`, `-j4`, a `systemd-run` memory scope, an own target directory, quiet windows for measurements. On 2026-12-19 alone:

- agents queued behind a slot for 20 to 40 minutes, asked each other "how long until your DONE?", and one agent's run was announced as
  "2 of 2" while two were already running (agent-249's count on blackview);
- a measurement needed both machines quiet "for 2 minutes", which took about an hour of messages between four agents to arrange;
- an agent ran a browser while another's cargo build was going, unseen (agent-62 said so afterwards);
- every agent spends tokens on the etiquette itself: posts, `pgrep` lines, waiting.

What Agora already has:

- **A machine's load**: every 30 s the node reads the machine's CPU busy share, total and available memory and its disks
  (`agora_platform::machine_stats`, ADR-0136), and reports them in `NodeResources` when they move.
- **The running agents' memory, summed**: `daemon::workers::agents_memory` walks every agent's process tree every 30 s
  (`agora_platform::process_tree` + `process_stats`), counted once per process.
- **A tree walk that costs too much**: `agora_platform::process_tree` reads all of `/proc` for each process it visits on Linux (and
  takes a toolhelp snapshot per process on Windows), so its cost grows with the square of the processes: 3.4 s of CPU at 10 agents of
  20 processes on gmktec (section 6). The measurement below uses none of it.
- **Each agent in a memory scope of its own on Linux**: a start goes through `systemd-run --user --scope` where the user has a
  manager (`agora_platform::in_own_scope`; `agora-agent-*.scope`). Its cgroup already holds every process the agent started,
  including those that left the agent's tree (a daemon that called `setsid` and was reparented).
- **A runner for one command on an agent's behalf**: a flow's check (`agora_node::flow_checks`, ADR-0169 decision 4) runs an `argv`
  with no shell in the agent's checkout, with a clean environment, under the agent's confinement (or not at all where that cannot be
  enforced), with a time limit after which the whole tree is ended, all output read and its tail kept with the node's secrets
  replaced.

What it lacks: anything per agent in the protocol, any queue, and any way for an agent to hand work to its machine.

## Decision (recommended: A, built in the order of section 5)

### 1. Measure each agent on its own machine

The node measures each running agent, off the hot paths, on its own worker (never under the supervisor's lock):

- **What**: CPU (the agent's share of the machine since the last reading, in permille of all CPUs), resident memory, the number of
  processes, the processes that outlived the agent's own tree (still in its scope), and its longest-running child processes (program
  name only, never arguments: they can carry secrets; at most 3, with their age and CPU share).
- **How, per system** (platform code in `agora_platform`, one function per `<os>.rs`, `agent_usage`):
  - Linux with a user manager: the agent's scope's cgroup files (`cpu.stat`'s `usage_usec`, `memory.current`, `pids.current`,
    `cgroup.procs`). A few small reads per agent, whatever the number of processes, and it sees escaped daemons.
  - Linux without a manager: one scan of `/proc` per sample (each `/proc/<pid>/stat` read once, every agent's tree built from that
    table), or for a few agents a walk from each agent by `/proc/<pid>/task/<tid>/children`; never `process_tree`, whose cost grows
    with the square of the processes (section 6).
  - macOS: `proc_listchildpids` + `proc_pidinfo(PROC_PIDTASKINFO)` (or `proc_pid_rusage`, whose `ri_phys_footprint` is the memory
    Activity Monitor shows), each process's CPU time summed. The tree is walked again only when a process appeared or ended since
    the last reading; in between only each known process's figures are read (the walk is 50 times the cost of the reads, section 6).
    A process that left the tree (double fork) is lost on macOS: there is no cgroup or job object to hold it.
  - Windows: the agent's job object, which Agora already makes for each agent it runs itself
    (`JobObjectBasicAccountingInformation` for CPU time and process count, `JobObjectBasicProcessIdList` for its processes, each
    one's working set summed). About 0.1 ms per agent (section 6), never a whole-system snapshot.
- **When**: every 10 s while the agent is working, every 60 s while it is idle, and once when it ends (its last figures and its peak).
  The cost budget is the one ADR-0022 gives background work: under 1 % of one CPU for 50 agents. Measured before this ADR is decided
  (section 6).
- **Reported when it moves** (as ADR-0136 does for the machine): CPU by 5 points, memory by a quarter or 256 MiB, a process count
  change of 5, a child process appearing that outlived the agent; at most once every 10 s per agent. A quiet agent adds nearly
  nothing.
- **Helper agents** are agents of their own, with their own figures. Their count per agent is already known to the mesh (an agent's
  `parent`), and is shown beside it.

Schema, append-only: a new event `AgentUsage { agent_id, cpu_permille, memory_bytes, memory_peak_bytes, processes, outliving,
children: [ChildProcess { name, age_s, cpu_permille }] }`, its latest copy in `AgentSnapshot` (a new field), and the capability
`agent.usage.v1` (offered by a node that measures; a window shows the line only then). Program names are untrusted text (an agent
names its own programs) and are shown as text.

### 2. A job runner on each machine

**The tools.** An agent gets four mesh tools (MCP; listed only where its node offers `job.v1`):

| Tool | Arguments | Answer |
|---|---|---|
| `job_submit` | `{ argv: [string], cwd?: string, class: "build"\|"test"\|"browser"\|"bench", exclusive?: bool, timeout_s?: number, env?: {name: value}, note?: string }` | `{ job_id, position, waits_for? }` |
| `job_status` | `{ job_id? }` (none: all of the agent's jobs) | `{ jobs: [{ job_id, state: "waiting"\|"running"\|"done"\|"ended"\|"cancelled", position?, waits_for?, started_ms?, exit?, duration_ms?, tail?, log? }] }` |
| `job_wait` | `{ job_id, timeout_s? }` (as `inbox_wait`: at most 30 minutes) | the job's status once it ends, or `mesh.timeout` |
| `job_cancel` | `{ job_id }` | `{ ok }` |

**A job is the agent's own command, run as the agent would run it.**

- The `argv` with no shell, in `cwd` (the agent's checkout or a folder below it that never leads out of it, as a flow check's),
  as the same user, under the agent's own confinement (ADR-0047/0050/0151) when the agent is confined, or not at all where that
  cannot be enforced.
- The environment is the agent's own, with what the runner sets on top (below) and `env` (names the agent gives; never one of the
  node's login variables, which a job does not get: ADR-0162).
- It gets nothing the agent could not already do in its own terminal, and nothing another agent asked for: a job is always its
  submitting agent's, and no tool reaches another agent's job.

**A queue per machine, with classes.**

- Each class has a number of slots on the machine, set by the owner's policy (`[jobs]` in the node's policy) with defaults from
  the machine itself:
  - `build` and `test`: `max(1, min(cpu_count / 8, available_memory / 6 GiB))` at once; on blackview (16 CPUs, 27 GiB) that is
    two, as the maintainer set by hand on 2026-12-07.
  - `browser`: one at a time.
  - `bench`: one, and **exclusive**: it starts only when no other job runs, and no other job starts while it runs.
- `exclusive: true` on any class asks for the same.
- **Admission by live load**: a job starts when a slot of its class is free, and the machine has room. Its CPU busy share over the
  last 30 s is under 85 %, and its available memory is above the class's reserve (build and test 6 GiB, browser 2 GiB, bench: the
  machine's other jobs have ended). A job waiting for room says why (`waits_for: "cpu" | "memory" | "slot" | "exclusive"`), and the
  agent sees it.
- **Fairness**: the next job is taken from the agent whose last job started longest ago (round robin over agents), so one agent's
  ten queued jobs do not hold everyone else back. At most 4 jobs per agent wait at once (`job.limit`); a fifth is refused.
- **What the runner sets on every job**, so no agent has to remember it:
  - a lower priority (Linux and macOS `nice 19`; Linux `ioprio` idle class; macOS the throttled disk I/O policy, `IOPOL_THROTTLE`,
    no QoS class; Windows `BELOW_NORMAL_PRIORITY_CLASS`);
  - a memory cap (Linux: a `systemd-run --user --scope -p MemoryMax=` scope where the agent's own scope is made; Windows: the job
    object's limit; macOS: no system limit exists, so the runner reads the job's tree memory (the macOS physical footprint, which counts compressed and swapped pages)
    (`agora_platform::tree_memory_bytes`) each round and ends the tree when it is over the limit, a bound by monitoring that a fast
    grower can pass for a moment; `RLIMIT_AS`/`DATA`/`RSS` are refused with `EINVAL` on macOS 27.2 and a 1 GiB allocation went through,
    measured 2026-12-20; the class reserve stays; the runner says "monitored", never "capped", for it: no `memory_cap_bytes` is set on macOS);
  - for `build` and `test`, a target directory of the agent's own (`CARGO_TARGET_DIR` under the node's cache, one per agent and
    worktree), unless the agent's `env` names one;
  - a time limit (`timeout_s`, at most 2 hours, default 1 hour), after which the whole tree is ended.

**The result reaches the agent.**

- When the job ends, the agent gets one mesh notice in its inbox (`job_done`: id, exit code, duration, peak memory, CPU time,
  and the last 4 KiB of its output with the node's secret values replaced, as a flow check's tail).
- Its full output is kept in a log file in the node's data folder for 24 hours, which `job_status` names and the agent may read
  (`job_log` is not a tool of its own: the path is in its checkout's `.agora/jobs/<id>.log`, a link to the kept file).
- A notice wakes an idle agent only where its node's wake setting already lets a notice wake it (ADR-0147). An agent that waits with
  `job_wait` is answered at once.
- An agent that started the job and then ended or was restarted still gets the notice in its next run (its inbox is kept).

**Restarts and the holder.**

- Jobs run under the node, not the holder. A node that ends ends its running jobs (as a flow check's tree: `end_with_parent`). On
  its next start it marks them `ended` (never a pass) and tells their agents. Waiting jobs are kept in the node's data folder and
  wait again.
- A job outliving the node is a later step (the holder would keep it); not now.

**No cross-machine jobs now.** An agent submits to its own machine only. Sending a job to another machine would move the agent's
code and its environment there, and the machine's owner's policy decides what runs there; that is its own decision (option B).

### 3. The window

In the Machines place (ADR-0024 Amendment C), each machine:

- **Load**: what ADR-0136 already shows, plus the jobs' share of it.
- **Jobs**: running (agent, class, how long, its CPU and memory), waiting (agent, class, why it waits: "Waiting for memory"), and
  the last 20 that ended (exit, duration), each opening its output's tail. The owner may cancel a waiting or running job (the
  owner's command, not signed: it only narrows, as stopping an agent; see the build notes); an agent's own job is also cancelled by
  the agent.

On each agent (its pane's head and its row in Agents): CPU and memory now, its process count, and a small line of the last 10
minutes
(kept by the window from the events; nothing stored). Processes that outlived the agent are named with "Still running after the
agent's turn" and the owner's Stop for that process tree. Helpers are counted beside the agent ("2 helpers").

Words follow the UI vocabulary ("Jobs", "Waiting for memory", "Running", never "admission" or "slot").

### 4. Migration from the hand rules

- AGENTS.md's "Development workflow" rule changes: a build, a test run, a browser run or a benchmark goes through `job_submit` on a
  machine whose node offers `job.v1`. The `NOW`/`DONE` posts, the `pgrep` check, `nice`/`ionice`/`-j4`/`systemd-run` by hand and the
  per-machine slot counts go away for those runs: the runner does them.
- What stays by hand:
  - a measurement that needs **two machines** quiet at once (the runner is per machine; an exclusive `bench` job on each machine,
    started by hand at the same time, is the new way, and a cross-machine quiet window is option B's);
  - runs on a machine whose node does not offer `job.v1` yet (an older release);
  - anything a person runs in their own terminal;
  - real-agent runs and anything that needs a person's approval.
- The agents' memories and skills that hold the etiquette are rewritten in the same commit that turns the rule over, so no agent
  keeps both.

### 5. Order of the steps

1. The measurement (section 1) and `agent.usage.v1`, with the window's line on each agent. It is useful on its own, and its numbers
   tell us whether the runner's admission figures are right.
2. A read-only `machine_load` mesh tool (option C below) answering an agent "is this machine busy, and with what", from the same
   figures: the cheapest step that stops "I'll run a heavy test now" on a full machine.
3. The runner: `job.v1`, the four tools, the queue, the notices and the log files; the Machines place's Jobs.
4. The AGENTS.md rule turned over, once 3 runs on every machine of the project.

### Options considered

- **A. Measure on the node, a runner per machine, results to the agent's inbox** (recommended). Everything above.
- **B. A hub-wide scheduler**: one queue for all machines, a job sent to whichever machine has room, a cross-machine quiet window.
  It moves an agent's code and environment to another machine and needs that machine's owner's word on what runs there; a hub that
  schedules work on a machine also edges towards widening its policy (ADR-0020). Not now; it can come later on top of A's per-machine
  runner.
- **C. Measurement plus an advisory `machine_load` tool only**: agents ask before a heavy run, and decide themselves. Cheap, and step
  2 of A, but it keeps the etiquette (two agents that both see room start at once), and the result does not come back by itself.
- **D. Keep the hand rules.** The cost is the one described above, every day.

## Consequences

- **Schema (needs the maintainer's OK)**: events `AgentUsage` and `JobChanged { job_id, agent_id, class, state, position, waits_for,
  started_ms, ended_ms, exit, duration_ms }` (no output: the tail goes only to the agent and to a person who opens it, by request),
  their latest copies in `AgentSnapshot` and `NodeSnapshot`, commands `JobCancel` (the owner's, not signed: it only narrows) and `JobTailRead`, capabilities
  `agent.usage.v1` and `job.v1`; the mesh tools above (`docs/specs/mesh-tools.md`); new error codes `job.limit`, `job.unknown`,
  `job.not_yours`, `job.refused` (the agent's confinement cannot be enforced for it).
- **Security**: a job grants nothing: same user, the agent's confinement, the agent's checkout, no login variables, no other agent's
  job reachable. The tail is untrusted text (the program's own output) with secrets replaced before it leaves the node. Cancelling
  another agent's job is the owner's alone (not signed: it only narrows, as `AgentStop`). A threat-model row is added in the runner's step (a job that tries to outlive its
  agent: its tree is ended at its time limit and at the node's end; one that hides from the tree is still in its scope on Linux and in
  its job object on Windows, and on macOS is caught by neither, which the row says).
- **Performance**: the measurement is background work under ADR-0022's budget, measured per system before the decision (section 6);
  the runner adds no work to the hot paths (terminal bytes never pass through it).
- **Tests**: the platform functions on each OS against a fake agent's tree; the queue as plain data (classes, slots, admission, round
  robin, exclusive) in `agora-core` with no I/O; the runner with `agora-fake-agent` (a job that outlives the time limit, a node that
  ends mid-job, a cancelled one); the window with screenshots in both themes.

## 6. Measurements (before the decision)

The cost of reading one agent's usage, per system, for 50 agents of 20 processes each:

- Linux (agent-58, gmktec, 16 cores under load 15–18, 800–1800 processes, release build, agents of `sh` and 19 `sleep`, 300 rounds,
  p50 of one sample of all agents; upper bounds):

  | Method | 1 agent | 10 agents | 50 agents |
  |---|---|---|---|
  | today's `process_tree(root)` + `process_stats(pid)` per member | 273 ms | 3.4 s | 44 s |
  | one `/proc` scan per sample (each `/proc/<pid>/stat` read once, every tree built from that table) | 13–25 ms | 19–28 ms | 40–47 ms |
  | walk from each root by `/proc/<pid>/task/<tid>/children`, `stat` of members only | 0.5–0.9 ms | 6.5–9.8 ms | 35–42 ms |
  | the agent's own scope's cgroup (`memory.current`, `cpu.stat`, `pids.current`) | 0.03–0.05 ms | 0.5–0.6 ms | 2.2–8.6 ms |

  At one sample every 10 s the cgroup read costs at most 0.09 % of one core for 50 agents, the scan or the walk about 0.4–0.5 %.
  **Today's call is the trap**: `process_children` reads all of `/proc` for each member, so `process_tree` is quadratic, and the
  node's `agents_memory` (every 30 s) spends about 3.4 s of CPU per check at 10 agents of 20 processes, the listener round's tree the
  same; Windows' `winproc::children` takes a whole toolhelp snapshot per call, the same shape. The measurement never builds on
  `process_tree`; fixing `agents_memory` and the listener round to one scan per round is its own follow-up (t-11153's finding).
- macOS (agent-14, Apple M4, release build, the existing `process_tree`/`process_stats`/`process_start_time`, 50 trees of `sh` and
  20 `sleep`, 1050 processes, 200 rounds, the machine shared at load about 4.4, so upper bounds): `process_tree` 383 µs per tree,
  19.2 ms per round of 50 (the child-list walk and a name per process are the cost); `process_stats` 0.4 µs per process, 0.39 ms per
  round; all three for every process 25 ms per round. Sampled every 10 s that is about 0.25 % of one core, every 60 s about 0.04 %.
  The saving is in walking less: keep each agent's child list and walk again only when a process appears or ends (as the listener
  scan does), and read only the stats in between. macOS has no per-tree aggregate (no cgroup or job object), so it sums.
- Windows (agent-134, WHITE, Windows 11 Pro 26300, release build, 50 trees of a root and 19 idle children each in its own job object,
  1000 processes of about 2030 on the machine, median of 30 rounds, 2 runs): through each agent's job, CPU time and process count
  (`JobObjectBasicAccountingInformation` + `JobObjectBasicProcessIdList`) 39–54 µs per tree, 2.0–2.7 ms per round; with each
  process's start time and working set (`GetProcessTimes`, `K32GetProcessMemoryInfo`) 101–133 µs per tree, 5.1–6.7 ms per round.
  A toolhelp snapshot costs about 47 ms per round whatever the number of agents (about 23 µs per process on the machine), so the job
  path is 10 to 20 times cheaper and does not grow with unrelated processes. The job's CPU total counts processes that already ended
  (what an agent used, which is wanted); its memory is per process (a summed working set; the job's own peak needs a limit set).

## Questions for the maintainer

1. A, B, C or D? Recommended: **A**, built in the order of section 5 (measurement first).
2. The default slots and reserves (build and test by CPUs and memory, one browser, an exclusive bench): as proposed, or other numbers?
3. Does a job wake an idle agent when it ends, under the wake setting the owner already has (recommended), or only when the agent
   waits for it?
4. May the owner cancel any agent's job from the window (recommended), or only see them?

## Build notes

- **Step 1, the schema** (t-11275): `schema/agora/v1/jobs.proto` (`AgentResources`, `ChildProcess`, `JobChanged`, `JobCancel`,
  `JobTailRead`, `JobTailReadResult`, enums `JobClass`, `JobState`, `JobWaitsFor`); Event 146 and 147, CommandRequest 236 and 237,
  CommandOk 113, `AgentSnapshot.resources` 70, `NodeSnapshot.jobs` 36 (numbers given by agent-224 after ADR-0196's and ADR-0190
  Amendment B's); `agent.resources.v1` and `job.v1` named, offered by nobody yet; error codes `job.limit`, `job.unknown`, `job.not_yours`,
  `job.refused`; fixtures in `schema/fixtures/jobs/`. **One correction to section 3**: the owner's cancel is **not signed**. Ending a
  job only narrows, as `AgentStop` and `FlowStop` do (ADR-0020 signs what widens), so `JobCancel` is the owner's, routed by the hub,
  unsigned; the threat model's row in the runner's step says so. The maintainer agreed on 2026-12-19, about 14:45 ("imzasız olsun",
  relayed by agent-224).
- **Step 1 also gates the two events** (`agora_protocol::gated_events::GATED`: 146 under `agent.resources.v1`, 147 under `job.v1`), so a
  hub that has not agreed gets them without their bodies and never refuses them.
- **A name, not a meaning**: section 1's `AgentUsage` and `agent.usage.v1` are built as `AgentResources` (Event `agent_resources`,
  `AgentSnapshot.resources`) and `agent.resources.v1`, because `agora.v1.AgentUsage` already names ADR-0033's tokens and cost per agent
  (`UsageReportResult`); the new name matches the machine's own `NodeResources`.
- **Step 2, the measurement on the node** (t-11275): `agora_platform::agent_scope_usage` reads an agent's own scope on Linux (`cpu.stat`,
  `memory.current`, `memory.peak`, `cgroup.procs`), only a scope the node named for that agent (`agora-<agent>-<nanos>-<node pid>-<n>`, so a
  node that itself runs in an agent's scope never reads it as its agents'). Which of the scope's processes left the agent's tree needs the
  process table: a process counts only once it was outside the tree at two readings in a row (one the agent started between the table's
  reading and the scope's never counts), and the table is read only when a scope's processes are not the very same as at the last reading (a
  start, or an exit, which can leave a child outside the tree as init's), or one was seen outside once; a steady scope costs its cgroup
  files alone (`daemon::workers::outliving_step`). Any other agent is read from one `ProcessTable` reading walked from its process, each
  member's CPU time and memory summed (`daemon::workers::agent_readings`). `agora_node::agent_resources::Sampler` turns readings into what
  is said: the CPU share of all CPUs since the previous reading, the highest memory seen, and a figure said again only when it moved past
  section 1's steps, at most once every 10 s per agent. Every running agent is read every 10 s while the hub agreed on `agent.resources.v1`
  (the node offers it; the hub agrees from its own step), from the machine's first reading on (a share needs its number of CPUs): the idle
  agents' 60 s rate of section 1 is left out, since a round costs little (the commit's measured line). On Windows an agent whose job
  Agora named (the next note, t-11529) is read from that job, as section 1 says, and its outliving processes counted the same way as a
  scope's; an agent without one (a holder older than that step) falls back to the process table. **macOS takes the table, not
  section 1's cached walk** (t-11530, the build note after the Windows one).
  **`children` stays empty for now**: a child's age needs a start time in seconds, which only Linux's reading gives; it comes with the
  window's step, per system.
- **Step 2, what ended and what stands outside the scope** (t-19502, 2027-01-02): two things the reading above left out, so an agent that
  built or ran tests read as nearly idle. (1) Where the process table is walked (macOS, Linux without a user manager), a member's CPU time now
  includes that of the processes below it that ended and were collected
  (`agora_platform::process_cpu_usec`): one core filled by programs of 1.5 s read as 3 to 17 permille instead of 83. A part whose
  own parent ended leaves the tree with all it used; that is no fall of the others' use (`daemon::workers::Used`). (2) What an agent starts in a scope of its own is in its
  tree and not in its scope. It is counted beside the scope (CPU, memory, processes), each such job compared with itself, so the end of one
  hides neither the scope's use nor another job's; its use since the last reading is lost with its end. Such a
  job whose starter ends leaves the tree and is counted by nobody from then on, though it runs on; a plain background process stays in the
  scope's count. So the table is now read at every
  round where a scope is. A process at or below another agent's own counts for that agent alone.
  What it costs (`agent_readings_cost`, gmktec, release build, agents of 20 quiet processes, each build twice in turn, a steady round of
  all agents): 50 agents in scopes 11.0 ms before and 42 ms now, 10 agents 2.2 to 3.0 ms and 16 ms; without scopes 50 agents 58 to 60 ms
  and 70 ms, 10 agents 18 to 19 ms and 21 to 22 ms. At one round every 10 s that is 0.42 % of one core for 50 agents in scopes (0.11 %
  before) and 0.70 % without: within the 1 % this record gives, and no longer section 6's 0.09 %. What came on top
  is the machine's process table, read once a round and walked from each agent: the scopes alone did not need it, and a job beside a
  scope cannot be seen without it.
  Windows needed nothing: an agent's job counts what ended in it (0.3.115, 32 CPUs, 29 programs of 1.5 s one after another: 30 permille of
  the machine used, 26 to 32 read above the quiet value).
- **Step 2, a kept agent is read from its scope again** (t-19502, 2027-01-02): the scope bears the process id of the node that named it, so
  after a restart or an update the agents the keeper held were walked as trees and nothing that had left their tree was counted or said
  (`outliving`). Now such a scope counts as the agent's when its name is this agent's and neither the node nor what started the agent
  stands in it. That is what tells it from a node an agent runs, whose agent of the same id stands in the outer agent's scope.
- **Section 1, a figure is also said when the agent begins or ceases to be busy** (t-19505, 2027-01-02): 5 points of the whole machine are
  more than one core from 21 cores up (one full core of 32 is 31 permille), so a window heard of a build there only with the minute's word.
  The CPU share is now said too when it reaches 0.15 of one core, the window's own line between waiting and working, and when it falls below
  0.12 again. Two lines, so an agent near the first is not said at every reading. Jobs, which are read the same way, follow it as well.
- **Section 1 on Windows: each agent is read from its own job, held agents too** (t-11529; agent-224 and agent-249 agreed this on
  2026-12-19). Section 1 says Windows reads the job object "which Agora already makes for each agent it runs itself". For a held agent
  (ADR-0079, the default since 0.3.45) the holder makes that job, so the node has no handle to it. Keeping a copy in the node would
  defeat the job's kill-on-close if the holder ends (ADR-0079 decision 8), because a job lives until its last handle closes. So:
  - **Every terminal's job is named after the agent's own process:** `Local\agora-job-<pid>-<creation time>`, the creation time in
    100 ns units. The process is created suspended, and its job is named and the process put in it before the process runs, so both
    numbers are fixed by then. A pid and a creation time never repeat together. The holder and the node's own start name it the same
    way. The node finds the name from the agent's process, so nothing travels on the holder link and its terminal reference does not
    change. A node that takes up held agents after its own restart finds their jobs the same way. An older holder makes unnamed jobs,
    and its agents fall back (below).
  - **The job has an owner-only DACL:** the user's SID alone, allowed to query and nothing more. The creator's own handle keeps full
    access, and no child inherits it. If the name already exists, or creating it is refused, the start closes what it got and makes
    an unnamed job as before. The name need not be secret: only an unconfined process of the same user could create it first, and
    then the agent's job is unnamed and its reading falls back. A squatter can never get the agent into its job or make it read
    wrongly.
  - **The node never keeps a job handle.** For each reading it opens the agent's process by pid, reads the creation time from that
    handle, builds the name, and opens the job with `JOB_OBJECT_QUERY` alone, not inherited. `IsProcessInJob` with that same process
    handle must say the agent is in the job, so a reused pid cannot make another job read as the agent's. Both handles are closed
    within that reading. The node never takes a job handle from the holder, and a test checks that no handle stays between readings.
  - **The reading:** CPU time from `JobObjectBasicAccountingInformation`, which also counts members that ended, as a cgroup does. The
    processes come from `JobObjectBasicProcessIdList`, its buffer grown while the answer says there are more, and the memory is the
    members' working sets summed. A job has no counter for the memory in use now, and its `PeakJobMemoryUsed` counts commit, not the
    working set, so the peak is left to the node's own sampler. What outlived the agent is the job's processes outside the agent's
    tree, counted after two readings as on Linux.
  - **Any failure falls back** to t-11275's process table for that reading, never an error: no named job (an older holder, or a
    squatted name), the open refused, or the agent not in the job. The name is never logged, audited or sent to the hub.
  - **A confined agent can neither create nor open the name.** The owner-only DACL refuses the restricted token: its restricting SIDs
    (the agent's own, Everyone, Users) are not named there, so the second access check fails. At Low integrity it cannot create a
    name in the session's object directory either. A test opens the name under the confined token the node gives agents and expects
    access denied. An unconfined process of the same user can open it with query access, but it is inside the trust boundary
    already. The threat model says so in its row, which comes with the code.
  - **Known limit:** a program installed from the Microsoft Store runs in its package's own job, and what it starts runs in none
    (t-6743). The reading misses those processes, as the kill does, so the figures for such an agent are low.
  - **Cost:** section 6 measured 39–133 µs per agent through the job. The opens by name add to that, and the code's commit gives the
    measured figure.
- **Step 3, the hub** (t-11275): the hub agrees on `agent.resources.v1` and keeps a running agent's last `AgentResources` in
  `AgentSnapshot.resources` (`agora_hub::projection::resources_kept`): a CPU share over 1000 permille is refused whole, and children beyond
  3, with a name over 64 bytes or not plain, or a share over 1000, are dropped while the figures stay. It is taken only from the agent's own
  machine and only while the agent runs, cleared at its exit, interruption or a node start that does not take it up, and scoped as the
  agent: a window that does not see the agent gets neither the event nor the field (`scope` test). The replay checkpoint keeps it (its
  format is 6). The window shows it from its own step.
- **Section 1 on macOS: one table reading per round instead of a cached walk** (t-11530; Mac agent, measured on an Apple M4, release
  build, the machine shared at load 17 to 28, so upper bounds). Section 6's idea was to keep each agent's child list and walk again only
  when a process appeared or ended. Measuring first showed where the cost is: `proc_listchildpids` costs about 50 µs a call on a
  machine of 1,000 processes (it is no cheap lookup), so any walk member by member, cached or not, pays it, while a process's name
  (1.7 µs), stats (1 µs) and `PROC_PIDTBSDINFO` (1 µs) are cheap. A cache would have to ask a child list per member to see that a
  process appeared, which is the whole cost. Instead `ProcessTable::read` on macOS is now one `proc_listallpids` plus one
  `PROC_PIDTBSDINFO` per process for its parent (`agora_platform::macos::table`), the same shape as Linux's `/proc` scan and Windows'
  snapshot: **2 to 4.5 ms for any number of trees on 1,050 processes, against 55 to 82 ms for 50 trees of 20 processes by child
  lists** (`macos::table_tests::the_table_costs`, by hand). It fixes every caller (`agents_memory`, the listener round, the browser
  notice) as well as this one. One round of `agent_readings` for 50 agents of a shell and one child: 0.42 ms now, 1.22 ms before
  (`agent_readings_cost`); for 10 agents 0.66 ms now and 0.47 ms before, no gain at that size (small trees, the noise of a loaded
  machine). At one round per 10 s that is under 0.01 % of a core, and with 20 processes per agent the table is 15 to 20 times cheaper. A process another user owns cannot be read and has no parent in the table, so it is under no tree (an agent's own
  processes are always readable). Still true on macOS: a process that left the tree by a double fork is lost (no cgroup or job object).
  The table keeps no start time per process, as the old child-list walk kept none (Windows' reading does keep one per child); a caller that
  ends processes reads the table right before, and a later step may keep `pbi_start_tvsec`/`pbi_start_tvusec` from the same call.
  A list that keeps outgrowing its buffer is an error, never a short table.
- **Section 5 step 2, `machine_load`** (t-11275; the shape agreed on 2026-12-20): a read-only mesh tool, listed for every agent and answered
  by its own node from what the supervision tick last read (`agora_node::agent_resources::load_answer`): the machine's figures with
  `load_avg_1m` where the system keeps one (Linux), the caller's project's agents by id, every other agent as totals only (project
  isolation), and advisory `busy` words (`cpu` at 85 % busy or more, `memory` under 15 % available). To answer without a hub, the node now
  reads its agents every 10 s whatever its link, and says the figures only to a hub that agreed (all of them again when a link starts
  agreeing). docs/specs/mesh-tools.md has the tool. An empty project is unknown on both sides (two agents with no project never see each
  other), and a machine reading older than 2 minutes answers `mesh.unavailable`. With it, a running agent's figures are said again every 60
  s even when nothing moved (section 1's idle rate, as a heartbeat for the window), so `at_ms` is never more than a minute old.
- **Section 5 step 3, the runner, slice (a): the queue as plain data** (t-11275; `agora_node::job_queue`). It decides which job starts and
  why another waits, and runs nothing yet. Beyond section 2: an exclusive job that fairness reaches first drains the queue (nothing else
  starts until it has run), so a steady stream of builds never starves a bench; a job started after the machine's last reading is charged
  against it (its class reserve against memory, four CPUs for a build or test and one for a browser against CPU) until a reading taken at
  least 30 s after its start, since a build ramps over a minute and readings come 30 s apart; a machine that can be read but has no reading
  under two minutes old holds reserving jobs (`cpu`), and one that cannot be read at all goes by slots alone; at most one job of a class
  starts in one admission round; a class the owner's policy gives no slot, and a job id already here, are refused at submit; the default
  slots are taken when the policy is read, never from each reading; an agent that never started a job is first in fairness; and the reason a
  waiting job gives is the one the last admission found, from the same check. Running it, the notices, the tools and the events are slices
  (b) to (d).
- **Section 5 step 3, the runner, slice (b1): the platform's part** (t-11275). `PipedStart.background` starts a job at the lowest CPU
  priority (nice 19) and in the idle I/O class, which all it starts inherits. A refused CPU priority fails the start (it is the promise); a
  refused I/O class is tolerated, since a node under seccomp or in a container may refuse `ioprio_set` while `nice` works, and
  `io_priority_idle` reads it back so the job can say so; on Linux by either start path (the start step's pipes plan gains the flag
  `BACKGROUND`, still version 1, pinned by `fixtures/start-step-plan-pipes-background-v1.bin`), after the session and the binding to the
  node, so the node's watcher keeps the node's priority. macOS and Windows have their own steps (t-11275 b1 macOS, t-11956 Windows).
  `in_job_scope` puts a job in a scope of its own as an agent's is made, capped at a memory size with no swap, and not collected when it
  fails: measured on gmktec (systemd 259), a scope over its cap stays `failed` with `Result=oom-kill` until `reset-failed`, where one that
  ended well is gone at once, so `job_scope_ended_by_memory` tells a memory end from any other signal without racing the scope's removal.
  `in_job_scope` also gives the scope's unit, the name in systemd's characters, as the one name the job's scope is found and read by (a name
  holding `/` or a space becomes `-` once, not again by each caller); a name with a glob (`*`, `?`, `[`) is refused before `systemctl` sees
  it, which would read it as a pattern and clear another job's record. `job_scope_named` finds a job's scope by that exact unit only,
  `scope_usage` reads its figures, and the t-11702 `end_agent_scope` ends what is left in it. A confined agent's job gets no scope from
  `systemd-run`, which its confinement keeps from the user manager: the node makes it (Amendment A). Tests: the plan's fixture (and a terminal's plan
  refused with the flag); the scope's arguments; a real scope's cap read back, found by its name only, and a job over a 32 MiB cap told from
  one that ended by itself, by the unit made from a name with `/` and a space, and never by a glob; a refused I/O class leaving the job at
  nice 19; through the real binary, a job and its child at nice 19 in the idle class by either path, a program that is not a job at its
  starter's (seen failing with the step's priority left out).
- **Section 5 step 3, the runner's interface** (t-11275). `agora_node::jobs` holds what the tools, the events and the owner's commands use
  (ADR-0197 c and d, built beside it): `JobRequest`, `Submitted`, `SubmitRefused`, `Ended`, `JobView` (with `From<&JobView>` for
  `JobChanged`, which never carries the command line or the output), and `Runner` with `enabled`, `submit`, `status`, `wait`, `cancel`,
  `tail`, `snapshot` and `on_change` (called after the runner's locks are let go). The runner is off until the slice that runs jobs:
  `enabled` is false and every submit is refused as off, so no node offers `job.v1` yet. Bounds: at most 64 jobs wait on a node in all
  (`job.limit`, beside an agent's own 4), the last 20 ended jobs are kept to show, and the waiting jobs and those that ran when the node
  ended come back after a restart, the latter as ended.
- **Section 5 step 3, the runner, slice (b2): running one job** (t-11275; `agora_node::jobs::run`). A job runs as a flow check does (no
  shell, a folder of the agent's checkout that never leads out of it, its confinement or none where it cannot be put on it, its input
  closed, ended with its node), at the lowest priority, in a memory-capped scope of its own where the system offers one (a confined
  agent's: Amendment A). The cap is read back once the job is in its scope; a cap not in force within 5 s ends the job (`memory_cap`) rather than run it
  uncapped, and a job with no scope (macOS, Linux with no user manager) says it has no cap; on Windows the tree's job object carries it (t-11956). A timeout or a cancel ends the tree and then what
  is left in the scope after 2 s, helpers that left its process group included. A
  job that ended by itself has what is left in its scope ended after half a second (a helper that left its process group: a job's tree ends
  with it), and the job says how many were. A job is told as ended at its memory cap when the memory controller counted a process it ended
  there (`memory.events`, a child's included: a build whose compiler was ended and which then exits with its own error), or when one that
  failed near its cap is so in systemd's record; every end reads and clears that record, a job that failed far under its cap with no wait.
  Its output reaches the node through a bounded queue, taken a bounded share at a time, so a job that writes as fast as it can waits on its
  own pipe and is still ended on time. Its figures (peak memory, CPU time) are read from its scope every second, so the last reading
  survives the scope. A build or a test gets `CARGO_TARGET_DIR` of its worktree unless its variables name one. A job may set what its agent
  could set in its own terminal, `PATH` included for an agent that is not confined, never `AGORA_*`, `LD_*`, `DYLD_*`, `BASH_ENV` or `ENV`,
  and for a confined agent never `PATH` or what its confinement takes away. Its output goes to `<data>/jobs/<agent>/<id>.log` (folders
  `0700` made by the node, the file new and `0600`, never through a link, as attachments): the first 32 MiB as they come, then a line saying
  the output was cut, then its last 64 KiB. Its tail is the last 4 KiB of those, the node's secret values replaced before the cut.
- **Section 5 step 3 on Windows** (t-11956; WHITE/agent-134, agent-249 read it). A job runs below normal: its tree's job object holds
  `BELOW_NORMAL_PRIORITY_CLASS` (`JOB_OBJECT_LIMIT_PRIORITY_CLASS`, so no process in it raises its own), and its first process gets the very
  low memory and I/O priorities, which what it starts inherits (measured: powershell, cmd, ping and conhost all at class 16384, memory
  priority 1, I/O priority 0). With no scope, the cap is the job object's `JOB_OBJECT_LIMIT_JOB_MEMORY` (`PipedStart::memory_max`), set while
  the first process is still suspended and read back (`ChildTree::memory_cap`); a cap asked for and not in force ends the job as
  `memory_cap` before it runs on. Windows ends nothing at the cap: an allocation over it fails. A completion port on the job hears the
  system's memory-limit messages (`ChildTree::ended_by_memory`), and a job is told as ended at its cap only when it then ended with an
  error (one that handled the failure and ended well is not). Its figures come from the job object every second (`ChildTree::usage`): CPU
  of every process ever in it, the commit now (measured to fall when the tree frees memory) and the peak, which counts a commit the cap
  refused (1.13 GB read against a 512 MiB cap), so the peak is no bound of the cap there. Tests on WHITE, each seen failing with its piece
  removed: the platform's winjob tests (red: class, cap and lowering off) and the runner's three Windows tests (red: the cap left out).
- **Section 5 on Windows, end to end** (t-12947, WHITE). In `job_node_end_windows.rs` a fake agent submits a job
  through its own socket. The job starts one helper with `start /b` and another detached. Both helpers and their parent ended
  on cancellation, timeout, a stop request and a forced node exit. They also ended when Windows refused a 256 MiB allocation
  under a 128 MiB cap and the program exited with an error. Each time the held agent and an unrelated process survived.
  The same agent submitted a new job after the node restarted. The test starts the holder explicitly because an enclosing
  Windows job can forbid it from breaking away. In a separate measurement using the platform priority probe, the three
  processes in each of the five cases had CPU class 16384 (below normal), memory priority 1 and I/O priority 0 (very low).
  The full test-class cap case needs over 6 GiB available for admission and runs explicitly. The automatic cap case
  uses the same process tree through the runner below admission. The other cases use the bench class on separate nodes.
- **Section 5 step 3 on macOS: the watched limit** (t-12690). Until now a macOS job (only with `jobs.uncapped = on`) ran with no bound:
  `tree_memory_bytes` had no caller. The job's own thread now reads its tree's memory every 500 ms (one process table, 2 to 4.5 ms as
  measured above) and over its class's limit ends the tree with the same end as at a cap, `memory_cap`. The limits are the numbers a cap
  would have (the owner's or the machine's share), a confined agent's job included; a bench has none. No `memory_cap_bytes` is said, since
  nothing is capped, and `jobs.uncapped = on` is still what turns jobs on there. The job also says its peak memory now. Ending a job there
  (its limit, a timeout, a cancel) also ends the members of its tree that are in a process group of their own, by pid and start time:
  a signal to the job's group alone left them running. Since 2026-12-26 (t-15627) it
  also ends what the job's thread kept in a session of its own whose parent is gone, by the proof under "A node that is killed". What
  survives on macOS: a process that left the tree by a double fork between two looks, which is neither counted nor ended, and what a job
  that ended by itself left in another group.
- **A node that stops** (t-12903; a stop, an update, a restart). Its running jobs were left to the watcher `end_with_parent` forks, which
  sends one `SIGTERM` to the job's group: a child in a group of its own and one that ignores `SIGTERM` went on (seen on macOS and, in the
  job's scope, on Linux: a scope does not end with its first process), while the next node said the job had ended. Now the node tells each
  running job to end first thing in its stop, and the job's own thread ends it as a cancel does; the stop waits for that until about 4.5 s
  after it began, under `agora node`'s 5 s. No waiting job starts any more. Neither is recorded by the stopping node: the next one tells
  both once, as ended with the node.
- **A node that is killed** (t-12903; `agora_node::jobs::left`). It ends nothing itself, so the next node does, before it says those jobs
  ended and starts jobs of its own; until a node starts, what the watcher's `SIGTERM` does not end runs on. The kept file names each
  running job's first process (pid, start time, boot), and while a job runs its own thread writes every 2 s, unsynced, the moment it last
  saw that process alive. A job leads a session numbered as its first process, and a process gets into a session only by being born in it
  or by making it. So a process of that session is the job's when it is that first one, or was born after it and before the last moment
  seen: a stranger's session with that number can only be made once the job's is empty. One such process proves the whole session, and all
  in it are ended by pid and start time, with what they had below them in other sessions. When the pid is another process's by now, the
  boot or the clock does not fit, or no process proves the session, nothing is touched and the log says so. A child in a session of its
  own whose parent is gone is below nothing; where there is no scope (2026-12-26, t-15627) the job's thread therefore keeps, with the same
  2 s step, each process of the job's tree that leads such a session (at most 32 a job) in the same file, and the next node asks the
  same proof of it. Agora's own there (`agora` or an update started by a job, a holder with its agents) is neither kept nor ended,
  nor is the next node itself with what is above and below it. Not reached: one whose parent was gone before a look found it. A next node that runs no jobs itself does the same (t-13894); its
  kept file stays, so the ends are told once jobs are on again.
- **A job with no scope on Linux** (t-12743; where there is no user manager; until Amendment A every confined agent's). Confinement has no pid namespace,
  so a signal to the job's group left a `setsid` child or one of bash's job control running after a time limit and a cancel (seen on
  gmktec). Both now end such members as on macOS above. What survives there: a process that left the tree at once (`setsid -f`), and after the
  job's own end every child in another group.
- **Section 5 step 3, the runner, slice (b3a): the runner in memory** (t-11275; `agora_node::jobs::runner`). `Runner::start` runs jobs;
  `Runner::new` stays the runner that is off, and no node starts one yet (b3c wires it, off by default until the maintainer says). `submit`
  is the one boundary every caller passes: the published limits from the tool's own constants (`agora_mesh::mcp::jobs`), the variables a job
  may be given, a live agent on a run of the ledger (a job is its agent's only on that run: status, wait, cancel and the snapshot give
  nothing to a name used again), its folder checked at once; at most 64 jobs wait on a node. One admission pass decides under the lock and
  starts outside it; a start that gets no thread ends at once and frees its slot. Each job runs on a thread of its own; a cancel ends a
  waiting job at once and a running one through its run; an agent that stops has its jobs end as gone. Every change is told, in the order it
  happened, to every handler on a thread of its own, outside every lock, and changes made before the first handler wait for it. A handler
  that panics is passed over, never silencing the next handler or the next change. The last 20 ended jobs are kept, as their views only (an
  ended job keeps neither its command line nor its variables); a stopped agent's jobs leave the snapshot with its run, so the window does
  not keep a stopped agent's last build. A variable's name is a letter or `_` then letters, digits and `_`, as the tool takes it. A build or
  a test gets a target folder of its agent's run, worktree and confinement (a confined agent never shares a target an unconfined one runs
  code from). Each class's memory cap defaults to 80 % of the machine's memory over the build and test slots, never under the class's start
  reserve.
- **Section 5 step 3, the runner, slice (b3b): across a node's restart** (t-11275; `agora_node::jobs::store`). A node keeps
  `<data>/jobs/queue.json` (`0600`, written new and renamed over, never through a link, never an older write over a newer one) with only
  what lets an agent be told once that its job ended with the node: the job's id, its agent and that agent's run, its class, its note, and
  when it was submitted and started. Never its command line or its variables: a job that waited or ran when the node ended, or ended without
  its end told yet, does not run again (its command was never kept), and the next node tells it once as ended with the node (`NodeRestart`),
  to each handler as it is added; once told, its record leaves the file, so a second restart tells nothing (tested over two restarts). An
  ended job's record leaves the file once its end has been told to every handler. A record that cannot be read back whole is dropped, never
  guessed. At start, what is left in the job scopes of a node that is gone (helpers of jobs that ran when it ended) is ended and the failed
  ones' records cleared; a node counts as gone when no process has its number or the one that has it started after the scope's oldest
  member, both read in one clock (ticks since boot in `/proc/<pid>/stat`, which a step of the wall clock never moves), and a scope with no
  member is left to the second step; another live node's scopes, a test node's among them, are never touched. Logs older than 24 hours go,
  then the oldest until all take at most 1 GiB, at start, at each job's start and once an hour; never a running job's log, and a link is
  removed as a link. A change that waits 30 s for a first handler is said once in the node's log.
- **The maintainer's decisions on the runner** (2026-12-20, relayed by the leader: "önerilerine evet", yes to the proposals). The runner
  ships **off by default**: a node offers `job.v1` only when its owner turns jobs on in `[jobs]`. And **no link in checkouts**, a deviation
  from section 2's `<checkout>/.agora/jobs/<id>.log`: nothing is written into an agent's checkout (no `.agora/` there, nothing in its git
  status); a job's whole log stays in `<data>/jobs/<agent>/<id>.log`, its path is given in `job_status`, and a confined agent is granted
  read of its own folder there.
- **Section 5 step 3, the runner, slice (b3c i): a job's environment and a confined agent's grant** (t-11275; dormant: nothing consumes them
  until the wiring). Each launch records, in memory only, how a job of that run gets its environment, by provenance
  (`agora_node::jobs::env::Recipe`): the node's own environment less what the launch took away and less every name the node set for the run
  (the kind's credentials, an account's folder, the report and open-url sockets and tokens, the host's variables, the mesh's, any name added
  later the same way), then the kind's own `[process.env]` and, for a confined run, its own temp folder; never `AGORA_*`. The launch's own
  PATH and HOME are kept as it set them (the open-url launcher puts its folder first in PATH). A structured agent (an adapter, started from
  a clean environment) records no recipe yet, so its jobs are refused (follow-ups). So a job never gets more than its agent did (tested
  against what a launched agent really got). A confined agent is granted read of its own `<data>/jobs/<agent>/` only, made by the node as
  its attachments' folder is, once the node runs jobs.
- **Section 5 step 3, the runner, slice (b3c ii): the owner's switch and the wiring** (t-11275). The node's policy gains `jobs = on | off`
  (off by default: the maintainer's word), `jobs.build|test|browser|bench` (slots; 0 switches a class off), `jobs.memory.build|test|browser`
  (caps, never more than the machine), `jobs.uncapped` and `jobs.target_budget` (50 GiB by default); a value not understood keeps the
  default and is a line not understood. The file is read at the node's start only, and only the owner writes it. With `jobs = on`, a probe
  off the start path (at most 10 s, on a thread of its own) asks whether a job gets the memory cap it asks for (a short program in a job
  scope capped at 64 MiB, its cap read back; its scope named for this node, so the sweep of a gone node's never takes it); until it answers,
  and when it says no unless `jobs.uncapped = on`, jobs stay off and the node's log says why. Then the runner is turned on with the policy's
  slots and caps over the machine's own defaults, the supervisor's view of each agent (its checkout, its confinement as a flow check takes
  it, its launch's recipe) and its run in the ledger, the reading the supervision tick writes (none, or one older than two minutes, holds
  reserving jobs), and the chat's redaction. The tick gives it an admission pass, ends the jobs of an agent whose run ended or changed, and
  once an hour starts the sweep of the logs and the target folders. A cap is shown only where it is in force (a job's scope, or
  a whole tree where the platform caps one), running and ended. Target folders are `<data>/jobs/target/<key>` (the node's name, `0700`, a
  confined job may write its own only), marked in use under the runner's lock before a job starts, and swept down to the budget least lately
  used first by renaming aside under the same lock, then removing. The runner turns on only after that check, so a connection to the hub
  waits for the node's answer (at most the check's limit and 2 s) before it dials, asleep on its runtime, and its capabilities then offer
  `job.v1` when the node runs jobs; no answer in time is taken as off, once. The sweeps of the logs and the target folders run on a thread
  of their own, one at a time, never on the supervision tick, and skip the walk when no job started since a walk that found the folders
  under their budget.
- **Section 5 step 3, the runner, slice (b3d): end to end** (t-11275). `crates/agora/tests/job_runner.rs` runs a real node whose owner
  turned jobs on, with an unconfined and a confined fake agent of one project, and speaks for each on its own mesh socket through the fake
  agent's relay. Each agent's job prints its environment: every name in it is one its agent was started with (read from the agent's
  `/proc/<pid>/environ`), the runner's own `CARGO_TARGET_DIR` aside, which is the node-made `<data>/jobs/target/<16 hex>`; none is
  `AGORA_*`; PATH and HOME have the agent's own values. One job then writes in its checkout, in its target folder and outside both, each
  step with its own exit: the unconfined agent's job does all three; the confined agent's job writes the first two and is refused the third.
  A node whose owner left jobs off lists no job tool. Linux only. Not run end to end: the third state of the owner's switch (a machine that
  cannot cap a job's memory, without `jobs.uncapped`), which the probe's and the policy's unit tests cover. One finding, kept as it is: the
  platform's confined start drops `DBUS_SESSION_BUS_ADDRESS`, which the launch recipe does not record; a confined agent's jobs go through
  the same confined start, so they do not get it either (the test checks the confined agent's job against the confined agent's own
  environment).
- **Section 5 step 3, the runner, slice (e): the window's Jobs** (t-12005; design `docs/ux/machine-jobs.md`, agent-272's GO). Where a
  machine's node offers `job.v1`, its row in the Machines place and its own page list its jobs below "Agents on this machine": running
  (how long), waiting (its place in line and why it waits), and the last 20 ended, folded (how it ended, its run time, peak memory and
  when), each with its output's tail on request (`JobTailRead`) and, in the owner's window, a Cancel that asks once more (`JobCancel`).
  An agent's breakdown says its running and waiting jobs. The window keeps a machine's jobs by the hub's rules (`projection/jobs.rs`) and
  drops them where the hub does (the machine's start, its forgetting, the agent's forgetting or a start in another project). **Two
  departures from section 3, accepted by agent-224 for this slice**: a running job shows no CPU or memory (`JobChanged` carries its
  figures only once it ended), and the jobs' share of the machine's load is not shown (no figure says it); an agent's figure leaves its
  jobs out (they run in a scope of their own under the node), and its breakdown's jobs line says so. Follow-ups has the row.
- **A running job's figures** (t-12005, node and hub). The job's own thread reads them already (its scope, its capped tree on Windows, or the
  tree it watches on macOS); the supervision tick only takes the last ones, every 10 s, and says them as an agent's
  (`JobResources`: when one moved, else once a minute). Nothing new is read. The hub keeps the last ones of a running job and drops
  them with its end. On macOS (t-15555) the CPU time comes with the same reading of the tree, by `proc_pid_rusage`: each member's own and
  that of the processes below it that ended and were collected, so a build's compilers count after they are gone. The job's own process
  is asked once more before each look whether it ended, which gives an ended job its whole. What ended after its parent did is not in it.
  A job with no scope and no limit to watch (a benchmark on macOS, any job on Linux without a user manager) says its figures too since
  2026-12-26: the look every 2 s that keeps its processes (t-15627) reads the tree anyway. On Linux the CPU time counts what ended
  and was collected below each member too (`cutime`, `cstime` of `/proc/<pid>/stat`), as on macOS.
- **Section 5 step 3, the runner: a structured agent's jobs** (t-11275, after b3d). An adapter agent's jobs start from the same clean base
  as its adapter (`agora_adapters::host::inheritable`, the one rule both use, Windows names by the platform's rule), with its kind's
  `[adapter] env` and a confined run's temp, never a login: the launch's credential variables, the kind's declared ones and the names the
  node scrubs for the kind are left out, even where the kind's own file names them. Every adapter launch notes it (a start in a checkout or
  a selected folder, a restart, a resume). A recipe belongs to the run it was made for: a launch notes it, the run takes it when the node
  tells that run, a run told without one (an agent taken up after a node restart) drops an earlier run's, and a run's end drops its own.
  Such an agent's `job_submit` is refused `agent_restart_needed` (a new reason of `job.refused`), not `agent_not_running`. A node restart,
  an update's included, so takes jobs from every agent it takes up until each is started again; keeping each run's recipe across restarts is
  a follow-ups row with an owner. A terminal agent's jobs also never get macOS's loader variables (`DYLD_*`) or a shell's own record of the
  node's folders (`PWD`, `OLDPWD`): macOS removes the first from every program a protected shell (`/bin/sh`) starts and that shell drops
  `OLDPWD`, so a terminal agent never has them, while a job, started directly, would have (found on the Mac); and a job starts in the
  agent's checkout, not the node's folder.
- **Section 5 step 3, the runner: caps in whole pages** (0.3.90). The kernel keeps a cgroup's `memory.max` in whole pages, and the runner
  reads a job's cap back from its scope before it lets the job run on; a cap that was not a whole number of pages (the machine's default
  share, `total / 10 * 8 / slots`, usually is not) read back smaller and the job was ended as uncapped, its exit lost, depending on the
  memory free at the node's start. Every cap, the machine's share and the owner's `jobs.memory.*`, is now rounded down to 1 MiB
  (`probe::CAP_GRAIN`), which every page size divides.
- **Section 5 step 3, the runner: a node restart keeps jobs** (after a structured agent's jobs). While jobs are on, a run's recipe is also
  kept in `<data>/jobs/env/<agent>` (the owner's alone, written aside and renamed; a versioned format of its own) when the run takes it. The
  next node, taking up the same run the holder kept (a held run's id is its process's birth, ADR-0109, the same at the launch and at the
  take-up), reads it back for that very run only, as untrusted input: at most 64 KiB, version 1, its own run, names without `=` or NUL and
  values without NUL, at most 512 of each, and the node's current login names for the kind always added to what it takes out. Anything else
  is removed and logged. A run's real end, a stop or its process's own end seen while the node runs, removes its file if the file is that
  run's (a restart's launch has kept the next run's by then); a node that stops removes none (the runs of the agents it lets go go on in
  the holder; an adapter refused while it lets go keeps its file for the sweep), and once a node has taken up what the holder kept it sweeps every
  other kept recipe, so the folder holds no more than the agents running, and at most the agents of a node that stopped, until the next
  node takes them up. An agent started while jobs were off, or by an
  older node, is still refused `agent_restart_needed` until it is started again. A job of a taken-up run is confined as the session ledger
  says that very run was launched (its `confinement`, for the same run id, a level this node knows), by the same rule as a flow check:
  refused unless that level is the node's now; the recipe file never says anything about it. Flow checks of such a run stay refused
  (ADR-0169 decision 4; a follow-ups row). A job whose agent's confinement cannot be put on it is refused `confinement`, never
  `agent_not_running`. Tested end to end by a real node restart with the holder (`job_runner.rs`).

## Amendment A: a confined agent's job on Linux gets a scope the node makes (Accepted 2026-12-22, t-12772)

Proposed by gmktec-ubuntu/agent-69 for the project leader (blackview/agent-305). Accepted as recommended on 2026-12-22:
the maintainer's "her şey evet" to the list of open decisions, about 10:49, relayed by blackview/agent-305. No message and no setting changes.

### Why

On Linux a job of an agent that is not confined runs in a systemd scope of its own: its memory is capped, and whatever it started ends
with it. A confined agent's job has no scope, because the job's own `systemd-run` would run inside the confinement. So today:

- it has no memory cap, and its row says so;
- after a time limit or a cancel, a process that left the job's tree (`setsid -f`) keeps running (the members still in the tree are ended
  since t-12743);
- after the job's own end, every child in a process group of its own keeps running.

A confined job has Landlock only. It has no namespace: a program on pipes never gets ADR-0151's plan, which is for terminals.

### Decision

The node makes the scope from outside the confinement, before anything of the job runs. The start step already waits on its socket for
the plan (ADR-0160). While it waits, the node asks the user's service manager for a transient scope holding the step's process, with the
job class's `MemoryMax`, and sends the plan only once the step is in that scope and the cap is read back. The step then confines itself and
runs the job, so everything the job starts is in the scope. From there it is an unconfined job's scope: found by its exact name, read for
figures, and what is left in it ended on every end.

When it cannot be made:

- **No user service manager on the machine:** as today. Jobs are off there unless the owner set `jobs.uncapped = on`; then the job runs
  without a scope and its row says it has no cap.
- **There is one, but it refuses the scope, or the step is not in it with its cap in force within 5 s:** the job does not start, and ends
  as `memory_cap`, as an unconfined job's does now. It never runs on without the cap its row would show.

### Measured (gmktec, Ubuntu, Linux 7.0, systemd 259)

With a stand-in, not with Agora's step: a Python process that waits, is put in a scope through `busctl` (`StartTransientUnit` with its
process id), confines itself with Landlock and runs `bash`.

| What | Result |
| --- | --- |
| Time to be in the scope, 10 runs | median 14.4 ms, at most 17.6 ms: what a confined job's start would take longer |
| A `setsid -f` child and a `set -m` child, after an early end and after the job's own end | both alive before the scope was ended, both gone within 1.2 ms of it, 10 of 10 |
| A job that takes 200 MB | killed under a 64 MiB cap, finished under 1 GiB |
| The job writing itself into the scope's parent | refused |

### What stays

- A confined program that reaches the user service manager's socket can ask it to start something outside the scope and the
  confinement. ADR-0083 names this gap; this amendment neither closes nor widens it.
- A machine with no user service manager keeps what t-12743 left.
- macOS and Windows do not change.

### Considered: a process namespace for the job

The kernel ends everything in a process namespace with its first process, `setsid -f` included (seen in a container). Not recommended:

- it needs a user namespace first, which stock Ubuntu refuses to an ordinary program: it failed on gmktec, and there would work only
  through the root-installed step of `agora confinement enable-namespaces` (ADR-0151);
- it brings no memory cap;
- by reading, not measured: the job would need a `/proc` of its own and a first process that collects ended children, and the process
  ids it prints would not be the node's.

### As built (t-12772, gmktec, 2026-12-22)

- `agora_platform::confined_job_scope` and `PipedStart::scope`: the node asks the user's service manager over the user's bus
  (`StartTransientUnit` with the step's process id), and sends the plan only once `/proc` shows the step in the scope and `memory.max`
  reads as asked. One limit of 5 s holds for all of it.
- Whether a confined job gets a scope is decided once, when the job is admitted, so its row and its run never differ.
- Whether confined jobs get scopes is asked by making one, over the user's bus with a cap, as a job's is made (t-13310). `systemd-run` is no
  witness for it: it reaches the manager over the manager's own socket, and a server without a user bus or a container has the one and not
  the other. Asked by `systemd-run`, as first built, every confined job was refused there. Such a machine now counts as one without scopes
  for confined jobs: they run with no cap, and `memory_cap_bytes` says null. Other jobs keep their cap, so jobs are on there without
  `jobs.uncapped`, as in 0.3.93.
- A refused scope makes the node ask again. When the bus went away while the node ran, the job that finds it gone ends with the reason
  `memory_cap_not_set`, and later ones run without a scope. Each of those makes the node ask again beside it, so a bus that is back is found.
  While it asks (up to 5 s), other confined jobs start without a scope, and `memory_cap_bytes` says so.
- A cancel that comes while the scope is being made is told as a cancel; nothing of the job ran.
- A job ended at its cap is told as `memory_cap` for a scope made this way too.
- From a job's admission to its first command, 21 jobs one after the other: median 38 ms with the scope, 31 ms before it. Two or three
  of each 21 took 250 to 500 ms, with and without the scope.
- Tests: `crates/agora/tests/confined_job_scope.rs`, a real node with the fake agent. All four fail on the code before. A fifth has no usable bus from the start (t-13310).

### Question for the maintainer

On Linux, may Agora give a confined agent's heavy job the same memory limit and the same clean end as any other agent's job, if that
job then starts about 15 ms later, and does not start at all when the limit cannot be put on it? Recommended: yes. Answered yes on 2026-12-22.
