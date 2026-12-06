# ADR-0155 slice 2 schema supplement (t-2128), for the maintainer's decision

agent-193, 2026-12-06, reviewed in shape by agora-ac (docs/reviews/2026-12-06-t2128-leader-grant-plan.md). All additive. The approved
slice 2 schema (`team_grant_set` = 190, `agora-team-grant-v1`, `team.leader_give.v1`, three error codes, `task_give`) names no field
on an existing message and no way for a grant to reach the machines; ADR-0155 point 4 needs both. Without this supplement only a
project on one machine gets the leader's gives (its node is writer, stamper and receiver), and the window cannot show a grant.

1. `ProjectTeam` `grant` = 5 (`TeamGrant`): the grant in force, absent when none. Scoped like `AgentSnapshot.first_run_id`: the
   signature, nonce and signer device id go only to the owner's windows; never in the agents' `team_status`/`team_role` answers.
2. `TeamChanged` `grant` = 9 (a grant issued or renewed at this version) and `grant_ended` = 10 (bool: the grant ended at this version:
   Remove, a leader change or unbind, or an expiry the writer saw). The writer's audit (decision 9).
3. `TaskDispatch` `leader_give` = 8, a new `TeamLeaderGive { uint64 team_version = 1; bytes from_run_id = 2; TeamGrant grant = 3; }`: a
   give the leader made under a grant (absent for a person's dispatch). The receiving node checks the owner's signature against its own
   trusted devices, the stamped run against the grant's bound run, and the version and grant against what it kept (C2), without trusting
   the carrier.
4. A hub-to-node `CommandRequest` `team_statement` = 199 carrying one `TeamChanged`: a full restatement of a shared project's team at
   each Welcome that agreed `team.leader_give.v1`, then each change, answered `empty`. Sent only to nodes with an agent or checkout in
   that project. A node refuses a statement below the version it kept, and a grant whose version is not the newest grant version it saw
   or not above the last end version it saw (C2). This is also what lets a node offer the team tools to a shared project's agents.

Not asked here: anything that widens what a grant can carry, or a grant for a non-leader.

Numbering note (agent-193, at the schema step): item 4's arm 199 was published first for `TaskTransfer` (t-3205's schema step, 200
for `TaskCheckpointProbe`), so `team_statement` is `CommandRequest` 201, the next free arm. Nothing else changes.
