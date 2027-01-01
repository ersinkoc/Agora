# Resource limits and cleanup

- **Per-node limits** (the aim; none is set today, see below): max concurrent agents, memory and CPU caps per agent where the OS allows
  (cgroups v2 on Linux, Job Objects on Windows, rlimits on macOS).
- **Disk:** worktrees consume space; the node reports usage per worktree. Cleanup policy: offer removal of
  worktrees whose branches are merged or abandoned for N days; never delete unmerged work without approval.
- **Runaway protection:** limits on output rate per terminal (coalescing), mesh rate limits, idle-agent
  timeouts (optional), and one control that stops all agents (planned, see below; today `agora down --agents` ends one machine's).
- **Fairness:** the hub schedules queued agent starts when a node is at its limit and shows the queue.

## Implementation status (Phase 2)

- **No limit on an agent is set today.** A number of agents (`NodeLimits::max_agents`) is in the code and only an internal flag,
  `--max-agents`, sets it; a refused start returns `node.resource_limit` with `resource` and `limit` and leaves no worktree behind. CPU time
  and memory of a process (`ProcessLimits`: `RLIMIT_CPU` on Unix, `RLIMIT_AS` on Linux, the job object on Windows) exist in the platform
  code and in the holder's wire format, and nothing sets them for an agent. A limit on the number of terminals was never set and was taken
  out (t-18703). A job's memory cap is another thing and is in force where the system offers one (ADR-0197).
- **Done:** worktree disk usage (`files::disk_usage`, `Supervisor::disk_usage`);
  output rate coalescing (`coalesce::Coalescer`: 16 ms / 64 KiB, so a lone keystroke waits at most one frame);
  mesh rate limits (`agora_mesh::broker::Limits`: 30 messages a minute per agent, 5 open asks, bodies and refs 16 KiB each, 1000
  messages kept per inbox; t-568: 30 tasks created a minute per agent through its own calls, 64 paths per `lease_acquire`, 256
  paths held per agent, 32 dependencies per task, deduplicated).
- **Not yet:** cgroups v2 memory/CPU caps on Linux (needs a delegated cgroup, so it is best-effort and will be
  added with the platform's service integration), Job Objects (Windows: each terminal runs in a job that ends its whole tree and could carry memory and CPU limits, ADR-0045; programs installed from the Microsoft Store run in their own job, outside these limits), worktree cleanup offers,
  idle-agent timeouts, the kill switch, hub-side start queue.

## Hub queues (architecture review R5)

- **Towards a node:** each node connection's command queue holds at most 1024 commands not yet written (`router::NODE_QUEUE_MAX`);
  one more is refused with `node.resource_limit` (`requests`) and was never sent, so a retry cannot run it twice. Each client may
  also have 256 requests waiting. `/api/metrics` shows the queue (`agora_hub_node_commands_queued`) and the commands written but
  not answered (`agora_hub_node_commands_unanswered`).
- **Towards a window:** terminal relays hold 512 frames and subscribers a bounded queue; one that is full is let go, never waited
  for. A relay resubscribes for a fresh terminal snapshot; a subscriber reconnects for what it missed, or a snapshot when too far
  behind (`agora_hub_relays_dropped_total`, `agora_hub_subscribers_dropped_total`).

## Known gaps (Codex review of 2026-11-09, `docs/reviews/2026-11-09-codex-platform-cli-workflows.md`)
- **Stalled terminal input** (fixed 2026-11-09). A program that never reads its input blocks `terminal.input`; the write now happens after the supervisor lock is let go, so ticks, stop and shutdown keep going (the blocked call ends when the process does). A bounded per-terminal queue would also bound the memory of waiting calls; not done.
- **Descendants that leave the process group.** Stop and node exit kill the agent's process group; a child that calls `setsid` is outside it and
  survives. On Windows the job object already contains the whole tree (a process can leave a job only if the job allows it, which this one does not), except a program installed from the Microsoft Store (such as Store PowerShell): Windows starts it in its package's own job and what it starts in no job, so ending the terminal's job leaves them running; closing the pseudo-console still ends those attached to it, so a stop ends them, but the job's memory and CPU limits miss them. This is a **known limit, kept on purpose** (t-3460, decided 2026-12-06): such a tree could be held only by sweeping it again and again (the package's process into a fresh job of its own, which nests under the package's job, and what it starts, which is in no job, into the terminal's job; measured on WHITE with Store PowerShell 7.7, probe `store_pwsh_job_probe` with `PROBE_ADOPT` in `crates/agora-platform/src/conpty.rs`), which costs a process snapshot per terminal per round and still misses what starts and ends between two rounds; it is not built. For the **stop** alone this decision changed (t-6743, 2026-12-13): at the kill the node walks the terminal's process tree once by its parent links and ends what is in no job of ours (`Inner::end_escaped` in `crates/agora-platform/src/conpty.rs`; test `killing_a_terminal_ends_a_detached_child_of_store_powershell_too`, measured on WHITE with Store PowerShell 7.7: a hidden `Start-Process` child no longer outlives a stop). Still open: the job's memory and CPU limits miss such a tree while the terminal runs, and a process whose parent has ended has no link left to follow. `agora doctor` notes a Store alias first on `PATH` for `pwsh` (`store-alias`). Confined terminals are unaffected: Store PowerShell does not start in them. Containment by cgroup on Linux is Phase 7; until then an agent that does this is not fully stopped.

