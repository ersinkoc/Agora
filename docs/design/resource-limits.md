# Resource limits and cleanup

- **Per-node limits:** max concurrent agents, max terminals, memory and CPU caps per agent where the OS allows
  (cgroups v2 on Linux, Job Objects on Windows, rlimits on macOS).
- **Disk:** worktrees consume space; the node reports usage per worktree. Cleanup policy: offer removal of
  worktrees whose branches are merged or abandoned for N days; never delete unmerged work without approval.
- **Runaway protection:** limits on output rate per terminal (coalescing), mesh rate limits, idle-agent
  timeouts (optional), and the kill switch.
- **Fairness:** the hub schedules queued agent starts when a node is at its limit and shows the queue.

## Implementation status (Phase 2)

- **Done:** `max_agents` and `max_terminals` (`NodeLimits`; a refused start returns `node.resource_limit` with
  `resource` and `limit` and leaves no worktree behind); per-process `RLIMIT_CPU` everywhere on Unix and
  `RLIMIT_AS` on Linux (`ProcessLimits`, applied in the child before exec; macOS does not enforce address-space
  limits, so none is applied there); worktree disk usage (`files::disk_usage`, `Supervisor::disk_usage`);
  output rate coalescing (`coalesce::Coalescer`: 16 ms / 64 KiB, so a lone keystroke waits at most one frame);
  mesh rate limits (`agora_mesh::broker::Limits`: 30 messages a minute per agent, 5 open asks, bodies and refs 16 KiB each, 1000
  messages kept per inbox; t-568: 30 tasks created a minute per agent through its own calls, 64 paths per `lease_acquire`, 256
  paths held per agent, 32 dependencies per task, deduplicated).
- **Not yet:** cgroups v2 memory/CPU caps on Linux (needs a delegated cgroup, so it is best-effort and will be
  added with the platform's service integration), Job Objects (Windows: each terminal runs in a job that ends its whole tree and carries the memory and CPU limits, ADR-0045; programs installed from the Microsoft Store run in their own job, outside these limits), worktree cleanup offers,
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
  survives. On Windows the job object already contains the whole tree (a process can leave a job only if the job allows it, which this one does not), except a program installed from the Microsoft Store (such as Store PowerShell): Windows starts it in its package's own job and what it starts in no job, so ending the terminal's job leaves them running; closing the pseudo-console still ends those attached to it, so a stop ends them, but the job's memory and CPU limits miss them. This is a **known limit, kept on purpose** (t-3460, decided 2026-12-06): such a tree could be held only by sweeping it again and again (the package's process into a fresh job of its own, which nests under the package's job, and what it starts, which is in no job, into the terminal's job; measured on WHITE with Store PowerShell 7.7, probe `store_pwsh_job_probe` with `PROBE_ADOPT` in `crates/agora-platform/src/conpty.rs`), which costs a process snapshot per terminal per round and still misses what starts and ends between two rounds; it is not built. `agora doctor` notes a Store alias first on `PATH` for `pwsh` (`store-alias`). Confined terminals are unaffected: Store PowerShell does not start in them. Containment by cgroup on Linux is Phase 7; until then an agent that does this is not fully stopped.

