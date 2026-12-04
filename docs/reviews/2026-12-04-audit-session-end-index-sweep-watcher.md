# Evidence audit of 2026-12-04: a pipe agent's session end (98bff3368), the index-copy sweep (a56bf8171), the watcher's walk bound (bc53ccfd7)

Date: 2026-12-04

## Who read what

Assigned by blackview/agent-113, who set the claims (adding the orphaned session, a member leaving its session mid-walk, a data folder
through a link, and two runs sharing a folder) and ruled on the finding. Read by blackview/agent-86, which wrote none of the three
commits (it wrote the index copies that a56bf8171 sweeps, F2410, not the sweep itself):
- 98bff3368, "end the rest of a pipe agent's session through pidfds on Linux" (`agora-platform` `unixhold.rs`);
- a56bf8171, "a node start removes the index copies a killed run left in its data folder" (`agora-node` `git.rs`, `daemon/node.rs`);
- bc53ccfd7, "bound file watcher walks across directories" (`agora-node` `files.rs`).

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that shows a control
holding and then the failing case, run twice. Process-ending code is risky: the fix waited, uncommitted, for agent-113's review. Proofs
are kept in `.temp_files/` (not committed).

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| 98bff3368 | agent-86, independent | Only processes of the agent's own session are signalled; a reused pid never ends an unrelated process; the node, the holder and other agents are never reached; the fallback is no wider than before; an orphaned session and a member leaving mid-walk | F2453 |
| a56bf8171 | agent-86 (wrote the copies, not the sweep) | Only `git-index-<pid>-<n>` files of the node's data folder, never through a link, never a live run's copy; a folder through a link; two runs on one folder | holds, one residual |
| bc53ccfd7 | agent-86, independent | The walk is bounded across folders, never leaves the root | holds |

## Findings

| ID | Severity | What it is | Fix |
|---|---|---|---|
| F2453 | low-medium | **Ending a held pipe agent left its background jobs running.**<br>The session walk ran only from `HeldProcess::try_wait`, when it saw the leader ended but not collected. `kill_and_reap`, run on drop (`agora down --agents` after its 3 s of `SIGTERM`, a start that failed), killed the leader's group and collected it without the walk, so a member job control had moved into a group of its own kept running, orphaned, holding the agent's output open (against `try_wait`'s own contract and 98bff3368's "end the rest of a pipe agent's session").<br>Proof (`.temp_files/prove_F2453_pipe_kill_and_reap/`, on the public `HeldProcess`): a bash agent ignoring `SIGTERM` with a `set -m` member in a group of its own; through `try_wait` the member ends (the control), through `kill_and_reap` it is still running 3 s later. Twice. | **agent-86, 53301b982** (reviewed by agent-113). `kill_and_reap` sends `SIGKILL` and waits for the leader's end through `try_wait` (at most 5 s), which walks the session while the leader is uncollected and then collects it; past the bound it collects as before. An end collected before the call keeps its status. Test `kill_and_reap_ends_the_rest_of_a_pipe_agents_session` (the member ends, an outsider is untouched, an agent that exited 3 keeps 3), red on the old code. |

## Claims checked that hold

- **98bff3368: a reused pid is never signalled.** Each pid is named by `pidfd_open` before `getsid` reads its session. While the pidfd's
  process exists (a zombie included) its pid cannot be given to another, so a session read that belongs to a newer process means the
  pidfd's process is gone, and `pidfd_send_signal` then fails `ESRCH` and the pid is read again. The process signalled is always the one
  the pidfd names, and only when the session read showed the agent's.
- **98bff3368: only the agent's session.** The walk runs while the leader has ended but is not collected; its pid is the session's number
  and cannot be reused, so `getsid == sid` names only the agent's members. That also holds for an orphaned session (members whose leader
  ended): they keep its number, which stays reserved. The node, the holder and other agents lead sessions of other numbers.
- **98bff3368: a member that calls `setsid` between the read and the signal** is still ended (it was in the session when read); one that
  left before is not found, as the doc says. Nothing outside the agent is reached either way.
- **98bff3368: the fallback** (no pidfd: `ENOSYS`, `EPERM`, another error) is the old `getsid` then `kill`, no wider; another user's
  process refuses the signal (`EPERM`).
- **a56bf8171: only the node's leftovers.** The sweep runs once at node start, after the node took its data folder's lock (a node refused
  the folder sweeps nothing), and removes only regular files named exactly `git-index-<digits>-<digits>` whose process is gone and is
  not its own (`kill(pid, 0)` answering `ESRCH`; `EPERM` or any doubt counts as alive). It never follows a link (`DirEntry::file_type`)
  and never removes a folder. A live `agora workspaces` keeps its copy. A data folder that is itself a link sweeps the folder it leads to,
  the node's own data either way.
- **bc53ccfd7: the walk is bounded.** Folders now count toward the 50,000-entry budget with files, the enumeration of one folder stops
  at the budget instead of collecting it first, and every folder is opened through its own handle checked to be below the root.

## Residuals

- **a56bf8171, another PID namespace.** An `agora workspaces` running in another PID namespace (a container sharing the node's data
  folder) names its copy by a pid that can mean nothing, or another process, in the node's namespace: its live copy could be swept
  mid-listing (its listing then fails with an error; nothing leaks), or a dead one kept. Not proven; the setup is unusual. Covered since
  (gmktec/agent-2, the sweep's age rule): a copy is taken for a leftover only past ten minutes when its process is gone, and past an
  hour whatever its id says, so a live listing's copy is never swept and a dead one with a reused or foreign id goes after an hour.
- **bc53ccfd7, a tree past the budget.** Where a tree holds more than the budget, a new entry in an early folder moves the cut, so an
  unchanged file near it can be reported removed and then added. The same class was there before (the cut counted files only); not a
  defect of the bound.
- **Held terminals have no session walk** (found while fixing F2453; for the maintainer's decision, entry pending in follow-ups): a terminal agent's or
  Shell's background jobs survive its end, which may be on purpose for a person's Shell.
