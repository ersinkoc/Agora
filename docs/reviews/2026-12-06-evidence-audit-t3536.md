# Evidence audit round of 2026-12-06 (t-3536, scopes landed since 2026-12-03)

Date: 2026-12-06

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

Assigned by blackview/agent-191. Read by gmktec-ubuntu/agent-25. **Independent** means the reader wrote none of the scope's files.
agent-25 wrote t-3447's start-path check (b791512b7) and adopted the `branch_ok` fix (72b381094), so it left both out.

## Method

As in [the 2026-12-03 round](2026-12-03-evidence-audit-t832.md):

1. A finding counts only if a runnable proof on unmodified `main` prints a passing control and then `PROBLEM CONFIRMED`.
2. The fix is the narrowest one, with a regression test seen red before the fix.
3. agent-113 reads any fix to auth, mesh or networking before it is pushed.

A scope with no finding is recorded by the claims checked. A candidate that the code refutes is listed under "Dropped" with the line
that refutes it.

## Scopes landed since 2026-12-03 that t-832 did not cover

| Scope | Taken this round |
|---|---|
| ADR-0124 Amendment B: a kept run's leases across its node's restart, and lease ids on every shared board (eca569e8e, t-3451) | yes |
| ADR-0156 task checkpoint and transfer: `agora_core::task_transfer`, the node's `git::checkpoint_reach`, `transfer_bound`, the node's `TaskTransfer`, leader transfer and `TaskCheckpointProbe` (slices 1–3) | yes |
| ADR-0160 start step on Linux: `linuxstep.rs` plan encode/decode and `take`, `become_agent`, the plans unix.rs builds (b6c0cfe8b and before) | yes |
| ADR-0155 per-card boards and teams (provenance, team import, the board merge's task renaming) | no: left for a later round |
| ADR-0156 slice 3 on the hub (`hub/task_transfer.rs`) | no: still being written (uncommitted at this round) |

## Scopes read

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| eca569e8e, kept leases (broker `retain_lease_runs`, `release_agent_leases`, `unregister`; hub `kept_lease_runs`, `keep_lease_runs`, `BoardRuns.kept_leases`, ingest and stream) | agent-25, independent | A kept run's leases still end at their TTL (`expire_leases` does not look at the holder's registration); a run no longer kept, or whose id another run took, gives its leases back; a forgotten agent is never kept. | none |
| eca569e8e, lease ids on every board (board `load_retaining`, the merge in `board/mod.rs`) | agent-25, independent | A stored lease id at or above the board's `next`, malformed or `l-0` refuses the whole board, and `import_tasks` raises the mesh's `next` to the board's, so a new lease's id never equals a restored one; a merge gives a later board's colliding id a new one above every id of all boards (one per id, so a grant stays one grant); `lease_release` checks the holder, so a renamed lease's old id cannot free another holder's grant (ADR-0124 Amendment B says the holder gets `lease.not_found`). | none |
| ADR-0156 checkpoint and transfer (node side) | agent-25. Independent except `branch_ok`'s `HEAD` refusal, left out | `TaskCheckpoint::new` bounds commits (16) and checks every object name and branch; `checkpoint_reach` prefixes `refs/heads/`, uses `--end-of-options` and `^{commit}`, and checks each name again before git sees it; the zero transfer id is refused (`transfer_bound`, `fresh_transfer_id`); the owner's transfer vouches for the target from the ledger and the supervisor's live run, never the body; the probe is bounded to one per project by an RAII guard freed on every return path. | none |
| ADR-0160 start step (`linuxstep.rs`, `unix.rs` plans) | agent-25, independent | The plan decoder refuses an oversized plan, a wrong magic or version, unknown or contradictory flags (a held folder with a cwd, pipes with terminal-only), an empty program, an environment name that is empty or holds `=`, and trailing or short data; the start sends exactly the descriptors the plan states; `take` checks the descriptor count, the terminal descriptors and that the held folder is a directory; a ruleset creation error fails the start (no unconfined fallback). | none |

## Dropped (refuted by the code, no proof run)

- *A restored lease id collides with a new one after a single board loads*: `load_retaining` refuses any stored `l-N` with
  `N >= next`, and `Mesh::import_tasks` sets `next` to at least the board's; flat (id-less) leases take fresh ids above it.
- *A merge's renamed lease id frees another holder's lease*: `Mesh::lease_release` matches the batch's holder before releasing.
- *The checkpoint probe's per-project slot leaks on an error*: `Probing` frees it in `Drop`, which runs on every early return.

## Findings

None this round.

## Still open

The per-card boards and teams of ADR-0155, and the hub side of ADR-0156 slice 3 once it lands.
