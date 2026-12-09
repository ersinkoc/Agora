# Scoped member and viewer windows (t-5139)

Baseline `453835205`, macOS. The access contract is [ADR-0049](../adr/0049-team-mode-users-roles-and-audit-first.md), including
Amendments A and B. The [Team mode threat model](../security/threat-model.md#team-mode-adr-0049) describes the hub's responsibility
for snapshot projection, live events and commands. The review also covers the extensions for [project notices](../adr/0130-notify-the-dispatcher-and-project-on-task-acceptance.md),
[quota and checkpoints](../adr/0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md) and
[connection access changes](../adr/0106-a-window-is-told-the-role-of-the-person-it-signed-in-as.md).

## Findings

### Helper-parent metadata (`1e5b72e7f`)

The initial and live projections carried a helper's parent identity with the helper. The parent's project grant is independent of
the helper's. The scoped projection now checks the parent against the same agent visibility map used for agent state. It preserves
the helper and clears a hidden parent's identity, along with the related standing grant ID on a start event. It applies the same
check to starts, interruptions and snapshots. An unscoped window still receives the original relationship.

The regression uses two machines and two projects. A grant for `laptop/p` exposes the two helpers on `laptop/p`. The relationship
to a local parent in `laptop/q` and to a remote parent in `desktop/p` is withheld. Adding the parents' grants preserves both
relationships. The event check also covers interrupted helpers. The fixture uses plain projection state and synthetic identities.

`AgentStarted` and `AgentInterrupted` are the event bodies with explicit helper-parent fields. The only other copy is
`AgentSnapshot`. Scoped subscriptions always take a new snapshot, so the by-position backlog path serves unscoped windows.
Board refresh uses the same scoped snapshot path. Web and terminal clients use this common hub subscription loop.
Handoffs check both endpoint agents. Helper starts, ended requests and prompts use their command or mesh routes and do not add
another parent field to the window event stream. Map links derive from the same agent fields.

### Team roster (`bc00949bf`)

A shared Team snapshot originally kept every member on the board, including identities and run bindings on machines and in
projects outside the window's grants. The live Team update used the same board-level admission without filtering the individual
entries. Both projections now check each Team member against the board project on the member's machine. A live delta can retain
just its version so subsequent visible changes remain ordered. The regression checks snapshot members, live upserts, hidden
removals and preservation of visible changes. An assigned member whose agent has yet to announce itself follows the board's
existing rule for an unannounced claimer and remains visible only where the person holds the project on that member's machine.

`TeamChanged` carries identities in `upserted`, `removed` and the signed leader grant. The existing final send filter strips
the grant from scoped windows, and snapshots already keep it out. Team chat names a direct recipient only where that agent is
visible. Team restatements use the live path, while a node's own full statement is confined to the hub. The replay and refresh
paths are the same as for helper-parent metadata.

### Local-board route advice (`98b571397`)

`TaskRouteAdviceGet` checked only whether the person held the project somewhere. When it named a machine's local board, the
advice builder looked up the requested task on that board. With quota sharing enabled, its success or `task.not_found` answer
distinguished whether the task existed there. It could also describe candidates' placement relative to the task's holder. Now
the router requires the grant for that project on the named board machine. Shared-board advice still needs a grant for the
project on any machine, and the project's quota view follows the same policy as before. The router regression covers both roles.

## Coverage

| Surface | Check and result |
| --- | --- |
| Subscribe, resume and refreshed snapshot | Source review of `serve_client_loop`, `send_window_snapshot`, `filter_view` and overflow. A scoped subscription starts from a projected snapshot even when it supplies an old position. The local-board writer and shared-board opt-in govern their respective projections. |
| Machine, workspace, worktree and agent events | Source review of the exhaustive `Scope::admit` match and its learned IDs. Machine visibility follows the machine portion of a project grant. Worktree, terminal and approval checks follow the owning entity and update the applicable mapping on creation or removal. Agent parent relationships use a separate grant check, as above. The node records workspace binding before agent start, which is why the live binding follows the workspace at that point. |
| Shared-board live events and snapshot rows | `cut_shared_boards` and `project_board_event` enforce the same project and owner rules. Existing focused tests cover hidden owners, anchors, release reasons and reporters, as well as a snapshot overflow. A viewer with the project grant uses the same read projection. |
| Messages, handoffs, leases and previews | Source review plus existing Scope tests. Agent chat follows the sender placement described by ADR-0103. A handoff needs both endpoint agents. A lease follows its agent. Person chat follows the project or the named recipient's grant. The connection also checks who opened a preview or started the agent that suggested it. |
| Task reads and review answers | Source review of `route`, `task_read` and `task_review_read`. Task history clears the hidden agents and associated text. A review payload follows its reporter's visibility independently of the current task owner. Local reads require the project on their writer machine. Task titles and details are shown as written under the [previous audit ruling](2026-12-04-t945-scoped-board-audit.md#residuals-agent-113s-rulings). |
| Notices and anchor conversations | Project notice pages require a member's grant on the requested board. Existing duplex coverage confirms the authorized page, refusal for another project and disconnect when a command follows revocation. Anchor conversations route via the named agent's grant and node transcript checks. Viewer access to anchor conversations follows the role restriction in `route`. |
| Quota, advice, checkpoint and transfer | Source review of `quota_view` and `task_route_advice`. Sharing configured for a project exposes plan routes as specified in ADR-0156. Candidate agents must be visible. The holder's plan and leases follow the holder's visibility. A scoped window cannot read raw machine quota observations or the shared task checkpoint's contents. |
| Viewer commands and in-flight requests | `viewer_may` and the project gate are both applied. The window checks current access on every command and periodically disconnects after a role or grant change. A pending forwarded reply uses the connection's scope until disconnect, apart from reply-specific checks such as the GitHub preparation check. |

## Verification

The three focused assertions failed on an export of baseline `453835205`: the parent relation stayed in the cut, the Team cut
retained three entries instead of one, and the router admitted local-board advice without that machine's project grant. The hub's
existing `scoped_shared_board` integration tests exercise the board on two machines and check that a move to a hidden agent keeps
the task held while clearing the owner. The notice test exercises the member's role and grant over the normal window stream.

The helper change passed all 1,493 enabled hub tests and workspace Clippy on macOS. The existing debug `recent_messages_measure`
benchmark measured scoped snapshot p95 of 40.1, 143.6 and 70.8 µs, versus 47.1, 145.6 and 82.0 µs in the baseline's three cases.
It measures snapshot projection and encoding.

With all three fixes, 1,495 hub tests passed on macOS and 22 measurement tests stayed ignored in the regular test run. Workspace
Clippy, formatting and the documentation check passed. A separate comparison with the same snapshot benchmark measured baseline
p50 of 36.2, 123.8 and 63.3 µs and final p50 of 36.1, 124.2 and 63.2 µs. The corresponding p95s were 39.0, 131.5 and 69.2 µs
at baseline and 38.8, 143.5 and 68.8 µs after the fixes. The benchmark fixture contains no Team roster entries.

## Boundaries

- Protocol section 1 documents the periodic entitlement check. The previous scoped-board audit observed frames between revocation
  and that check. This audit retains that documented timing and checks the next-command guard with the notice duplex test.
- The K21 handoff decision keeps the existing sender and endpoint rules, including handoff summaries as shared task text. Agent
  names assigned by a person remain in that person's settings as specified in
  [ADR-0140](../adr/0140-agent-names-are-kept-the-same-on-a-persons-devices.md).
- Machine resource events keep the documented whole-machine counts for a visible machine. Quota routes may name sharing machines
  under ADR-0156. Neither number nor route is a roster of agents.
- T29's platform confinement checks, the machine's authorization after command routing and production access are outside the hub
  projection check. The audit uses local synthetic events and in-memory test data.
