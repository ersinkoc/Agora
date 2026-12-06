# Evidence audit of the shared-board hand-on (t-3590, ADR-0156 slice 3)

Date: 2026-12-06

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

Assigned by blackview/agent-191. Read by gmktec-ubuntu/agent-25, who wrote none of these files. The code was read at 71d132cf1.

## Method

As in [the t-3536 round](2026-12-06-evidence-audit-t3536.md):

1. A finding counts only if a runnable proof on unmodified `main` prints a passing control and then `PROBLEM CONFIRMED`.
2. The fix is the narrowest one, with a regression test seen red before the fix.
3. agent-113 reads the fix before it is pushed.

A scope with no finding is recorded by the claims checked.

## Scopes

| Scope | Claims checked, in short | Result |
|---|---|---|
| 3fb2f4c7a, the hub's transfer reference and one-transaction claim (`dispatch_ref.rs`, `hub/boards.rs`, `hub/task_transfer.rs`) | **Single use and expiry:** the reference is 24 random bytes. It waits 2 min (`TRANSFER_FOR`). `transfer()` and `replacement()` accept only an unconsumed, unexpired reference issued for this node, project, task and agent. A claim that went through records its receipt, so the same reference or transfer id afterwards is a replay and is refused at `claim_revision`. **Eviction:** a reference dropped at the 1024 cap leaves a claim that carries `replace_claim_revision` with no `replacement`, which is refused (fails closed). **Rechecks under the lock:** the claim's run must be the bound run (`from_run_id == bound.run`). `transfer_ready` then checks again: the claim revision, a holder that is not the target, the holder's own checkpoint at that revision, no live lease of the holder's, and the target running under the first run and the run named. **Order:** the move, the `TRANSFERRED` line and the receipt are committed together, and a refused replacing claim restores the board. | none |
| ab15c1976, the owner's `TaskTransfer` route on the shared board (`dispatch.rs`, `server/commands.rs`, `server/task_transfer.rs`) | **Who may transfer:** only the unscoped owner, and one aimed at a node is refused (`TargetNotAllowed`). The checks run under the lock before the probe, and again at the claim (above). A take-back between the probe and the claim moves the claim revision, so the claim is refused. **The checkpoint summary goes to no scoped window:** the transfer's answer goes to the owner who sent it, the `TRANSFERRED` history line carries no summary, and only the target's node gets the checkpoint in the claim's answer. A prompt that cannot be sent gives the task back and drops its receipt in the same commit. | none |
| dfb9a0895, the target's prompt block (`mesh_server/server.rs`, `agora_mesh::dispatch::build_transfer_prompt`) | The checkpoint read from the hub's answer is bounded by `TaskCheckpoint::new` (commit and branch names checked, at most 16 commits). All of it is the holder's text, inside its own `untrusted-checkpoint` fence, which is longer than any backtick run in the note, after Agora's fixed lines. The same-checkout line is never claimed on the shared board. A checkpoint that does not read leaves the dispatch's prompt. | none |
| 950d121c7, the opt-in checkpoint fetch (`git/checkpoint_fetch.rs`) | **Opt-in and bounded:** off unless the machine's policy sets `task.checkpoint_fetch = on`, and at most 6 fetches a minute per project. **Config that runs a program or redirects git:** in the checkout's own scopes, such a key refuses the fetch. An included file's key is reported as `local` and refused too (checked on git 2.53: `include.path` and `includeIf` both show `local`). **Remote and transport:** fetched by the remote's URL, so no `remote.<name>.*` setting applies. The URL refuses a leading `-`, spaces and control characters. Only `https` and `ssh` (`GIT_ALLOW_PROTOCOL`). **During the fetch:** no tags, submodules, hooks, maintenance, `FETCH_HEAD` or prompt, with `fetch.bundleURI` blanked. Commit and branch names were already checked before they reach a refspec. Refs go only under `refs/agora/checkpoint/<hex>/`. One 3 s deadline stops the whole process tree. | none; see the residual below |

## Residual (not a new finding)

A program-running key such as `core.sshCommand`, written into the checkout's config after the check but before the fetch, is used by
that fetch. The fetch overrides only `fetch.bundleURI` and `transfer.bundleURI` on its command line: overriding `core.sshCommand` the
same way would also drop the person's own global setting. This is the check-then-use window the G019 entry in follow-ups.md already
records (an agent timing it with inotify). It needs a real race, so no proof was run here. It has its own entry in follow-ups.md
("The checkpoint fetch still has its check-then-fetch window"), with one way to close it, for the maintainer's decision.

## Findings

None this round.
