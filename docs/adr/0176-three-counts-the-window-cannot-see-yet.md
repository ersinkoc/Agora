# 0176. Three counts the window cannot see yet: a flow's use, and a folder's held work for a window that opens later

Status: Accepted 2026-12-12 with its schema (the maintainer, 2026-12-12: "11 öneriyi de kabul ediyorum")
Date: 2026-12-12

Proposed by gmktec-ubuntu/agent-42 for t-6467, with blackview/agent-224 (the project leader), so the maintainer can decide three schema
gaps the [follow-ups](../backlog/follow-ups.md) name in one go. It is a schema change, so nothing is built until the maintainer's OK.
Builds on [ADR-0169](0169-flows-how-a-projects-work-moves.md) (flows, decision 7: the budget and what the window shows) and its
Amendment A (the hub runs a shared project's flow), and on [ADR-0173](0173-the-leader-is-told-when-a-shared-folder-holds-work-too-long.md)
(a shared folder's held work).

## Context

Three things the window should show are known to their writer but carried by no message:

1. **A flow's checks used this hour.** The board's flow line and the Flow page say "up to 20 checks an hour" (`flow-facts-checks`),
   because no message carries how many checks the writer ran in the last hour. The writer keeps them (`agora_core::flow_run::FlowUse.checks`,
   the send times of the last hour) and pauses the flow at the limit (`Pause::ChecksSpent`), so a person learns of the limit only when
   it stops the flow. ([follow-up](../backlog/follow-ups.md): "A flow's checks used this hour are not shown".)
2. **A flow's tasks taken on a machine's own board.** The window counts the cards in a run of the flow (`tasksTaken`, from
   `TaskSnapshot.flow_run`). A run ends at Accept, and a card that left the flow no longer names it, so after two tasks the flow line
   and the Flow page say "1 of 10 tasks taken" while the writer counted 2 (`FlowUse.tasks_taken`, the number it pauses at). Retention
   can also remove done cards. ([follow-up](../backlog/follow-ups.md): "A flow on a machine's own board under-counts its tasks taken".
   The window counts a shared project's flow from its cards in the same way.)
3. **A folder's held work for a window that opens later.** The window reads `WorkspaceHeldChanged` as it arrives. The hub keeps the
   latest of each folder that still holds (`Projection.workspace_held`, t-5974 step 2b) but the snapshot does not carry it, so a window
   that connects after the event shows nothing waiting until the folder's machine says it again, which is at most one threshold later
   (2 hours by default). ([follow-up](../backlog/follow-ups.md): "A window opened later shows a folder's held work only from its next
   event".)

### Why an existing field cannot carry them

- `FlowChanged` (event 132) is the writer's audit of a state change (enabled, stopped, budget spent, expired, replaced), with the person
  and device who did it and, when enabled, the whole signed statement. Sending it on every check or task taken would put one audit
  record per check into the history and the event store, repeat the statement each time, and make "who changed the flow" mean "a check
  ran". `FlowInfo` is only the answer to `FlowEnable` and `FlowStop`.
- `TaskFlowRun` (`TaskSnapshot.flow_run`) is one card's run (its step, loop count, last note). A count of the whole flow does not belong
  on each card, and a card outside a run has none. Counting from cards is exactly what under-counts today.
- `FlowBudget` holds the limits the owner signed, not their use.
- `WorkspaceRegistered.files_changed` (in `Snapshot.workspaces`) counts every changed file of the folder, not the paths held past the
  threshold, nor the commits held ahead. `WorkspaceRegistered` is also the node's own event. A held field there would be one the node never
  sets and the hub sets only in the snapshot. `Snapshot.recent_messages` carries `MessagePosted` bodies only (ADR-0103), and a client
  ignores any other body there.

## Decision

### 1 and 2: the flow's use, live and in the snapshot

A new message, and the writer's event that carries it:

```proto
// ADR-0176: how much of its budget a flow in force has used, as its writer counts it.
message FlowUse {
  uint32 tasks_taken = 1;        // Tasks the flow took since it was enabled (`FlowUse.tasks_taken`, the number it pauses at).
  uint32 checks_this_hour = 2;   // Checks the writer sent in the last hour, as it counted them at the event's time.
}

// ADR-0176, capability `flow.use.v1`: the flow's use changed (`Event.flow_use_changed`).
message FlowUseChanged {
  string project_id = 1;
  bytes flow_sha256 = 2;         // Exactly 32 bytes: the flow in force whose use this is.
  FlowUse use = 3;
}
```

- `Event.flow_use_changed = 138`, a new body.
- `FlowInForce.use = 3` (`FlowUse`): the hub fills it from the latest `FlowUseChanged` of that board's writer for that `flow_sha256`.
  Any `FlowChanged` that enables a flow starts it again at zero, the same version enabled again included, since enabling gives a fresh
  budget (`FlowRuntime::enabled_again`).

**Who writes it.** The board's writer, the same one that writes `FlowChanged` and pauses the flow: the hub for a shared project
(producer `hub`, ADR-0169 Amendment A), or the machine's broker for its own board (producer: that node; the board is the producer's,
as `FlowInForce.local_board_node_id` says).

**When.** Whenever either count changes, as the writer's runner computes them on its pass (every second today:
`flow_driver::TICK`, `hub::flows::FLOW_TICK`). That includes a check leaving the hour, which lowers `checks_this_hour` without
anything else happening. At most one event a flow every 5 s, and the last count is always sent. The counts are bounded by the budget (at
most 100 tasks, at most 120 checks an hour), so this is at most a few hundred small events an hour for a busy flow.

**Scope.** As `FlowChanged` without its statement and actor: every window that sees the board's flow sees its use. The counts are numbers
of the owner's own signed budget and carry no content.

**What the window shows.** "6 of 20 checks this hour" (a new key beside `flow-facts-checks`) and "2 of 10 tasks taken"
(`flow-facts-tasks-used`) from the writer's counts, on the board's flow line and the Flow page.

**An older peer.**
- A node offers `flow.use.v1` and sends `FlowUseChanged` only to a hub that offers it. An older hub gets none, and its
  windows see no `FlowInForce.use`.
- An older node, or a hub that does not write a shared flow's use, sends none.
- Without `use`, the window shows what it shows today: "up to 20 checks an hour", and the tasks taken counted from the cards, which may be
  low. A window never shows a zero it was not told.
- An older window ignores the new event and field.

### 3: a folder's held work in the snapshot

- `Snapshot.workspace_held = 20`, `repeated WorkspaceHeldChanged`: the hub's `Projection.workspace_held` as it is, the latest
  event of each folder that still holds (an all-zero event, or a new process of that node, already drops it), with `workspace_id` in the
  snapshot's own form (as `Snapshot.workspaces`).
- **Who writes it.** The hub, from the folder's node's `WorkspaceHeldChanged` events, which it keeps today. The node changes nothing.
- **Scope.** Exactly as the live `WorkspaceHeldChanged`: an entry goes only to a window that sees that workspace (`scope.rs`: the owner and
  the project's members), so a window learns no folder's paths it could not see live.
- **Age.** The event carries its node's times (`oldest_held_ms`, `ahead_since_ms`, `threshold_ms`). The window reads them as it reads the
  live event, on that node's clock. No time is added in the snapshot.
- **An older peer.** An older hub sends no `workspace_held`. The window then shows held work only from the folder's next event, as today.
  An older window ignores the field.

### Numbers

Checked free on `main` at b99415865 and among the schema proposals in flight (ADR-0166 Amendment A asks for `AgentKind` 14 and 15 only):

| Number | Where | Highest used today |
| --- | --- | --- |
| `Event.flow_use_changed = 138` | `events.proto`, the `Event` body | 137 (`agent_reach_changed`) |
| `FlowInForce.use = 3` | `flow.proto` | 2 (`change`) |
| `Snapshot.workspace_held = 20` | `client.proto` | 19 (`flows`) |
| `FlowUse` 1–2, `FlowUseChanged` 1–3 | new messages | — |

## Consequences

- The window's flow line stops under-counting tasks and shows the checks before the limit stops the flow.
- A window that opens later shows a folder's held work at once.
- Each new number gets a golden fixture. No published message changes meaning: `FlowChanged` stays the audit of state changes, and
  `WorkspaceHeldChanged` stays the node's event.

## Alternatives considered

- **Add the counts to `FlowChanged`.** This would turn the audit into a usage feed (see Context), and would send the signed statement again on
  every check.
- **Put the use on `TaskFlowRun`.** That is per card. The whole flow's count would be repeated on every card in a run and missing when no card is
  in one.
- **Carry the check times instead of a count.** That would let the window age them out itself, but it compares the writer's clock with the
  window's. Since the writer already passes every second, it sends a new count when one leaves the hour.
- **Replay the last `WorkspaceHeldChanged` in `recent_messages`.** That changes ADR-0103's meaning (message bodies only).

## Build order (after the OK)

1. Schema and golden fixtures (`scripts/check-schema.sh`).
2. The hub keeps and scopes `FlowUseChanged` and fills `FlowInForce.use` and `Snapshot.workspace_held`.
3. The node's broker and the hub's runner send `FlowUseChanged` under `flow.use.v1`.
4. The window reads both, with en and tr words, screenshots in both themes, and the three follow-ups lines removed.

## Built

- Step 1, the schema (t-6467): `FlowUse`, `FlowUseChanged` (`Event.flow_use_changed = 138`, gated on `flow.use.v1`, named and held back
  on both sides until the hub and node steps), `FlowInForce.use = 3` and `Snapshot.workspace_held = 20`, with the golden fixtures in
  `schema/fixtures/flow-use/` (`crates/agora-protocol/tests/flow_use.rs`).
- Step 2, the hub (t-6467): `View::flow_use` keeps the board's writer's latest count for the flow in force on that board, by its exact
  32-byte hash, drops any other, starts again on an enable, keeps it through a pause and drops it with the flow; it never makes a flow
  in force. `FlowUseChanged` is admitted exactly where its board's `FlowChanged` is; `FlowInForce.use` and `Snapshot.workspace_held` are
  filled, the latter cut by the live `WorkspaceHeldChanged`'s own rule (`Scope::held_seen`) and fitted to the frame. The hub agrees on
  `flow.use.v1` (`HUB_CAPABILITIES`); no node offers it before step 3.
- Step 3, the writers (t-6467): a node offers `flow.use.v1`. After each pass, the node's flow driver (for its own boards) and the hub's
  runner (for a shared project) tell each flow in force's use when it changed, at most every 5 s a flow and always the last count
  (`agora_mesh::flow_drive::UseTold`, the hour from `FlowUse::checks_this_hour`). The node tells it with the teams' and flows' changes
  and states the count as it is then, zero included, right after a restate's `FlowChanged`; the hub stores its own. A failed hub store tells it again.
- Step 4, the window (t-6467): a window applies `FlowUseChanged` and `FlowInForce.use` only under the flow it holds in force on that
  board, by the same hash, while it is enabled or paused with its budget spent (`applyFlowUse`), and drops the count when the flow stops,
  ends or is replaced; the Flow page and the board's flow line show "2 of 10 tasks taken · 6 of 20 checks this hour" from it, and the
  cards' count with "up to 20 checks an hour" without it. A window that opens later reads each folder's held work from
  `Snapshot.workspace_held`. The three follow-ups lines are removed.
