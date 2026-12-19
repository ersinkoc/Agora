# 0185. Project-defined specialist roles in teams and flows

Status: Accepted
Date: 2026-12-14

## Context

ADR-0155 fixes five team roles. A person can specialize a first message, but two developers with different specialties still match the same role in ADR-0169. A project needs to distinguish them after a restart and when choosing a flow participant.

## Decision

Keep all five roles and their current bindings. Add a negotiated project role catalogue managed by the owner through the existing team writer. Each definition has an immutable project-local id, a revision, a display name, an icon from the window's reviewed set, one non-leader base role and bounded instructions. Reserve the built-in names. Leadership stays unique. Render unknown icons as a generic badge.

Add separate versioned commands and events for definitions, assignments and flow bindings. Bind assignment to the current run. An owner signs the exact definition revision in a flow. A specialist slot requires that exact assignment and revision. Preserve reviewer independence, permission checks, team version checks and all node limits. A rename or edit creates a revision. Deletion or a stale binding pauses affected steps for confirmation. Older clients may show the base role but cannot edit a specialist binding through a legacy command.

Expose the active definition in a negotiated team role read. Keep instructions separate from grants and from the system prompt library (ADR-0182). No role text is typed automatically into an existing terminal.

## Consequences

Requires explicit schema approval, new fixtures and independent review before implementation. Test two specialists sharing a base role, stale revisions, unsupported machines, reconnect, deleted definitions, duplicate names, reviewer conflicts and attempted leader escalation.

## Build notes

- **Step 14, activation (t-9230).** `flow.specialists.v1` is advertised by both writers in one commit: `SPECIALISTS_ENABLED` is on in the
  hub (`hub/flows.rs`) and the node (`control/flow.rs`); the hub agrees on it (`HUB_CAPABILITIES`), offers it in the unscoped owner's
  `Welcome` and publishes it to windows (`projection::PUBLISHED_CAPABILITIES`); a node that writes its own boards' teams offers it on its
  link. The switches stay, so turning them off makes a pinned flow unreachable from the wire again. Before it: steps 03 to 12 (the
  install, relay, step and claim checks, queued gives, the durable pause, the window's signing and set-up), the fake-agent acceptance of
  step 13 with restarts and a running check ended by the hub (t-9195, t-10412, `docs/reviews/2026-12-16-specialist-acceptance.md`) and
  ADR-0191 (the hub ends a check no run waits on). Still open there: the real-machine items of that review (real agents, two machines).
