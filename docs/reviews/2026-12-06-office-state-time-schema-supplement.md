# Office state time: schema supplement, for the maintainer's decision

agent-197, 2026-12-06, at agent-191's request. Additive only: one field on `AgentSnapshot`, plus one optional field on
`ApprovalSnapshot`. Nothing changes the meaning or shape of a published message, and there is no new message, capability, error code
or signing domain.

**The finding.** Office audit round 3 (`docs/reviews/2026-12-05-office-audit.md`, R3.2 and R3.4; found while building t-3114) showed
that after a reload the window forgets how long each agent has been in its state. The snapshot's agent has no state time, so
`apps/web/src/net/view.ts` starts every snapshot agent at `sinceMs: 0`, and only a live `AgentStateChanged` sets it. Until each agent's
state changes again, these stay blank: the close-up's `Waiting 3 min` (t-3114), the undated "Just now" request rows, and the desk tags'
`for 12 min`. The hub already has the time: each event's `Event.at_ms` reaches `Projection::apply`, and approvals already keep
theirs (`ApprovalView.requested_at_ms`, `crates/agora-hub/src/projection.rs`). The snapshot just doesn't carry it.

1. `AgentSnapshot` `state_since_ms` = 62 (`uint64`). This is the `Event.at_ms` (producer clock) of the event that put the agent in
   its current `state`:
   - an `AgentStateChanged` that changes `state`, or `AgentStarted`;
   - any other event the projection sets `state` from, such as an exit or an interruption.

   An `AgentStateChanged` that repeats the current state, or only flips `reported`, keeps the time. 0 means unknown: an agent
   restored from before this field, or a hub that does not fill it. Its scope is exactly that of `state`, because it says nothing
   beyond when `state` last changed. The window clamps it to its own clock, as it does `unread_since_ms`, so a node's clock ahead of
   the window's never shows a negative age.
2. Optional: `ApprovalSnapshot` `requested_at_ms` = 10 (`uint64`). It carries the `ApprovalView.requested_at_ms` the hub already
   keeps (the `ApprovalRequested` event's `at_ms`); 0 means unknown. It lets the request card and the close-up say how long the
   request itself has waited, even when the agent's state changed for another reason in between.

**Numbers.** These are the next free numbers on main at f2956b082: `AgentSnapshot` ends at 61 (`first_run_id`), `ApprovalSnapshot`
at 9 (`signed_detail`). No reservation in flight names either.

**Compatibility.** A window that does not know the fields reads 0, which is today's behaviour. A hub that does not fill them sends
0. Neither needs a capability.

**Build, once approved.** This is one schema step plus one build step:
- the schema and new golden fixtures;
- the hub's projection fills field 62 next to `state`, and field 10 from `requested_at_ms`;
- `view.ts` seeds `sinceMs` and the approval model's request time from them, and `askWaited` prefers the request time;
- `seedChanges` dates the "Just now" rows;
- `protocol.md`.

Not asked here: a history of states, or any time on `AgentStateChanged` itself (`Event.at_ms` already carries it).
