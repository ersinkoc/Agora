# 0174. A machine that refuses the hub's team says so in the window

Status: Accepted (the maintainer, 2026-12-11; option (c2), the signed reset, not now)
Date: 2026-12-11

Proposed by gmktec-ubuntu/agent-41 for t-2128 S7b, from the plan of blackview/agent-224 (project leader), 2026-12-11: "B: a Proposed ADR
for the hub-only event `TeamStatementRefused`, owner-scoped, shown on the machine card and the team, with (c2) as an option inside it;
commit it as Proposed and stop there."

Builds on [ADR-0155](0155-project-leaders-roles-and-presets.md) slice 2 (the hub states a shared project's team to the machines that keep
it, and each keeps the highest team version it took) and [ADR-0020](0020-approval-authority.md) (the hub cannot widen a node's policy).
Changes no decision of either.

## Context

Since t-2128 S7b a node keeps, per shared project, the highest team version, the newest grant version and the last end version it took
from the hub (`hub-teams.json`), and refuses a lower statement (`team.grant_refused` `reason` `version`). That is the fail-closed
direction of threat T118: a hub cannot bring an ended grant back by restating an older team.

A hub can lose versions without anyone meaning harm: it is restored from an older store or backup, or a standby takes over without the
last changes. Then every statement it sends is refused by the machines that kept newer ones. Those machines keep the team they had (its
leader, its roles and its grant, until the grant expires), and no change made on the hub reaches them until its version passes theirs.
The window shows the team as the hub keeps it, so the owner sees one team while a machine acts on another.

What is built:

- **Part A** (614368cc9): the refusal carries `kept_version` and `team_version`. The hub reads the answers off the router (bounded) and
  says each refusal once per (project, machine, kept, stated) in its log and as an audit row (`TeamStatement`, outcome
  `team.grant_refused`). A statement the machine takes clears it.
- **(c1)** (a2f48a18f): `agora team reset-kept PROJECT_ID`, run on the machine while its local service is stopped, drops what it kept of that
  project's team. Its next statement from the hub is taken whatever its version, and any grant in it is checked again whole.

What is missing is the owner learning of it where they look: the activity record and the hub's log say it, but the machines and the
team in the window do not.

## Decision

1. **A hub-only event.** `TeamStatementRefused { project_id, node_id, kept_version, hub_version, cleared }`, a new `Event` arm (the next
   free number, 133 today), producer `hub` only. A node that sends one is refused (`protocol.invalid_message` `field`
   `team_statement_refused`), as for `NodeCapabilitiesChanged`. When it happened is the envelope's `at_ms`.
   - The hub appends one when it first says a refusal for a pair of versions (Part A's once-per-pair rule, so a statement restated at
     every Welcome adds nothing).
   - It appends one with `cleared` when that machine next takes a statement of the project, or when the machine is forgotten
     (`NodeForgotten`). A refusal for a new pair replaces the old one.
   - The hub's in-memory record of what it said starts empty after a restart, so the next Welcome says a refusal that still holds again.
     The event is at most one per machine and project per change of versions.
2. **In the snapshot.** `ProjectTeam` gains `repeated TeamRefusal refused_by = 6` (`node_id`, `kept_version`, `hub_version`,
   `since_ms`), the refusals not yet cleared, so a window that opens later shows them. The hub's projection keeps it from the events.
3. **Owner only.** Like the team's grant (ADR-0155 slice 2), the event and `refused_by` go only to the owner's full windows. Members,
   viewers and scoped windows get neither, and neither is ever in an agent's `team_status` or `team_role` answer. The fix is the owner's
   (a command on that machine), and the versions say how far the hub is behind.
4. **In the window.**
   - **Machines:** the machine's row says, for each refusing project, "Keeps a newer team of PROJECT (version N) than your Agora (M)".
   - **The project's Team tab:** the same line for each refusing machine.
   - **What to do:** both offer the command to run on that machine while its local service is stopped
     (`agora team reset-kept PROJECT_ID`), with a copy button, and say that the machine keeps acting on its own copy until then.
   - **Words and style:** UI vocabulary ("your Agora", never "hub" outside Machines' role badge), design tokens only, and screenshots in
     both themes.
5. **Option (c2), not decided here: reset without stopping the machine.** The owner could reset from a running machine, signed with an
   owner device the machine trusts:
   - **What is signed:** a `TeamKeptReset { project_id, node_id, kept_version, nonce, expires_at_ms, signer_device_id }`, signed under
     its own context (`agora-team-kept-reset-v1`).
   - **How it arrives:** on the local control socket with this machine's terminal key (`tui-device.p8`), as `agora team reset-kept` does
     with a running node; later, perhaps, from the window, carried by the hub.
   - **What the node checks:**
     - the signer is one of the owner devices it trusts, and no trust is renewed;
     - `kept_version` is still what it keeps, so a replay after the next statement does nothing;
     - the nonce is unused and the reset has not expired.
   - **Why it stays an option:** it adds a signing context and a command whose only purpose is lowering a fail-closed number. With the
     hub carrying it, the hub that lost versions also carries the request to forget them, though it cannot make one up. (c1) already
     covers the case with one restart of the local service.

## Consequences

- A schema change: one `Event` arm and its message, one `ProjectTeam` field and its message (and, with (c2), a command and a signing
  context). It needs the maintainer's explicit OK. It gets golden fixtures and the protocol spec, and nothing is changed in a published
  message.
- A window or client that does not know the new arm ignores it (an unknown `oneof` arm), and an older hub sends none. No capability is
  needed for the event, since only the hub produces it. A node is unchanged unless (c2) is taken.
- Threat model T118's residual line names what the window shows. The event carries no grant, signature or member, only two numbers per
  machine.
- Part A's log line and audit row stay; the event is the window's copy of the same moment.

## Steps

1. Schema: the event arm, `TeamStatementRefused`, `TeamRefusal`, `ProjectTeam.refused_by`; fixtures and protocol spec.
   Built (2026-12-11): `Event` **134**, since the accepted ADR-0173 names 133 for `WorkspaceHeldChanged`; `ProjectTeam.refused_by` 6;
   fixtures in `schema/fixtures/team-refused/` and `v1/`; the hub refuses the arm from a node, and keeps nothing of it until step 2.
2. Hub: append on the first refusal of a pair and on clearing; the projection and the snapshot field; owner-only scoping; tests that a
   member's, a viewer's and a scoped window never get it, and that a restart says a standing refusal again once.
   Built (2026-12-11): an answer is owed to the record and the serving hub's loop writes it against what the record holds, so a
   refusal said again after a restart (in the log and audit trail, as Part A does) adds no event, and a statement taken clears one
   recorded before the restart too; forgetting the machine clears its refusals under the forget's lock. A standby writes none.
3. Window: the Machines row and the Team tab line with the command, both themes, an e2e step on a fake refusal.
   Built (2026-12-11): the owner's window keeps the refusals by folded project id (`net/teamRefused.ts`), from the shared team's
   `refused_by` and the hub's events; the machine's row and card and the shared project's Team tab show one line each, with the
   `agora team reset-kept` command to copy (`components/KeptTeam.tsx`). `scripts/e2e-team.mjs` raises the version the second machine
   keeps while it is stopped, sees both lines, runs `reset-kept` there and sees them go; `scripts/screenshots-kept-team.mjs` shoots
   both in both themes (`docs/ux/screens/kept-team-*.png`).
4. Only if (c2) is chosen: its schema, signing fixture, the node's check and the CLI path for a running node.

## Open questions

1. Should `cleared` be an event of its own (`TeamStatementTaken`) instead of a flag? Proposed: the flag, since one event keeps the
   projection's rule in one place.
2. Should a project member see that a machine is behind, without the versions? Proposed: no, because only the owner can fix it.
3. Is (c2) wanted, and only on the local socket or from the window too? Proposed: not now. Revisit if restarting a machine's local
   service to reset turns out to be a burden.
