# "Restart to apply" for a raised confinement: the plan (t-577)

Status: step 1 built (2026-12-01, t-577); steps 2 and 3 approved 2026-12-01 (the maintainer's "evet hepsine evet" of 2026-12-01, to agent-113's recommendation list), their schema fields included. Not built yet.

## What happens today

ADR-0047 decision 1: `sandbox = <level>` is every agent's default and `sandbox.project.<id>` / `sandbox.kind.<kind>` only raise it
(`off` < `worktree` < `worktree-offline`). The node reads its policy file once, when it starts (`daemon/node.rs`). A running process
cannot be confined later, so an agent the terminal holder kept through a node restart (ADR-0079) runs as it was launched, even when
the restarted node's policy now raises its project's or kind's level. Its next launch (a crash restart, a resume, Start again) gets the
raised level.

What the window can say about it: nothing. No protocol message carries an agent's confinement. `AgentStarted` and `AgentSnapshot`
have no such field, no node fact carries the policy's levels, and the only confinement wording in the window is the start window's
"acts without asking only while confined" refusal (`App.tsx`, `start-option-confined-only`). So the window cannot tell the launched
level from the policy's current one, and the follow-up's "shows its confinement as launched" was not accurate: it shows none.

The node itself cannot tell either after a take-up: the level a held run was launched with is not recorded anywhere (the session ledger
keeps its folder, options, settings, shared items and, since t-574, its account, but not its level).

## The plan

**Step 1, node only (no schema).** The session ledger records the level each run was launched with (`Entry.confinement`: `off`,
`worktree` or `worktree-offline`; not known for an entry written before), written at every launch the way t-574 writes the account
(the supervisor notes `sandbox.for_agent(project, kind).level` at `spawn_terminal` and at an adapter's launch; the node's tick writes
it). At a take-up the node compares it with the level its policy gives the agent now. `agora agent list` (local CLI, no protocol) can
then print `confined: worktree (a restart applies worktree-offline)`. This step alone is useful and needs no OK.

*Built:* `Entry.confinement` (the launched level, written only by the node that launched the run, so a take-up keeps the one before)
and `Entry.confinement_next` (what a launch would get under the running node's policy, which it read at its start), written on the
node's tick from `AgentView`. `agora agent list` keeps its lines and adds, on the error stream, `cli-agent-restart-confines-more`
for a running agent a restart would confine more and `cli-agent-confinement-unknown` for one whose launched level was never recorded
(unless a launch now is `off`). Tests: `hold_node` (a run launched unconfined, the node restarted with `sandbox = worktree`, the
ledger then says `off` and `worktree`; failed first), the ledger's round trip and the CLI's note rules.

**Step 2, schema (needs the maintainer's OK).** Two additive fields, so the window can say it:
- `AgentStarted.confinement = 37` (string, the level the run is confined at as a word; empty from an older node) and
  `AgentStarted.confinement_on_restart = 38` (string, the level a new launch of this agent would get now when it differs from
  `confinement`; empty when the same or not known). The node sends `AgentStarted` again at a take-up (`daemon/events.rs`, the
  `same_process` path), so a taken-up run says both there.
- `AgentSnapshot.confinement = 54`, `AgentSnapshot.confinement_on_restart = 55` (the next free numbers in both messages), from the
  hub's projection of those events, so a window that connects later learns them too.
- Golden fixtures for both messages; protocol.md and ADR-0047's built note say what the fields mean.

**Step 3, the window (after step 2).** In the UI vocabulary (docs/ux/visual-language.md), never the internal level names:
- the agent's details show "Confined to its folder" (`worktree`), "Confined to its folder, no network" (`worktree-offline`), or nothing
  (`off`, as today);
- when `confinement_on_restart` is stricter, a quiet note under it: "This machine now confines {kind} agents more. Start it again to
  apply." with the existing Start again action (resume where the kind can, as today). No new action, nothing automatic: a restart
  ends the running process, which is the person's call.
- Tests: the model's mapping from the two fields, the note shown only when stricter, both themes' screenshots, the visual regression.

## What is not proposed

- Restarting such an agent by itself: it would end a person's running work.
- Telling the hub the whole policy file: the node's policy stays the node's (ADR-0020); only the two words per agent leave it.
