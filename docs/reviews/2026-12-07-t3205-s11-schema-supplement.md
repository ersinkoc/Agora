# t-3205 S11 schema supplement: the leader hands a shared-board task on, checked by the target's machine

agent-193, 2026-12-07, for t-3205 S11 (ADR-0156 slice 3, Group B of
[the plan](2026-12-06-t3205-checkpoint-transfer-plan.md)). agent-191 accepted D2 to D4 and takes D1 (a) to the maintainer: this text is
D1 (a) written out, with agora-ac's P1 and P2 from its read of the S11 plan folded in.

The step is additive only:

- one new message, `TeamLeaderTransfer`;
- one field on `TaskDispatch` and one on `TaskCheckpointProbe`, both of that type;
- one capability.

Nothing published changes meaning or shape: `TaskDispatch.leader_give` stays "a give the leader made", and
`TaskDispatch.replace_claim_revision` stays "an authenticated owner's request" (agora-ac's P2). There is no new error code and no new
signing domain: the grant is the one `agora-team-grant-v1` already signs. The numbers are the next free ones on main at 31d408cef, and no
supplement in flight names these two messages (ADR-0086 E: `HubRecord` 12 to 15 and new messages; ADR-0117 S4: `ReleaseEntry` 10 and 11;
ADR-0041 C: Event 129, `NodeSnapshot` 29). The lead confirms them against the steps in flight before the proto edit.

## Why a new field (constraints from the plan)

1. A 0.3.58 node offers `task.transfer.target.v1` and reads no `leader_give`: given the replacing dispatch of S8b with a leader's
   grant beside it, it would claim under the hub's transfer reference as for the owner. A node with S8 refuses it (`leader_give` with a
   non-zero `replace_claim_revision`), but that only holds while the leader's hand-on looks like a give. So the leader's hand-on gets its
   own field, and the hub sends it, and the probe before it, only to a node that agreed the new capability (section 3).
2. The probe goes to the target before any dispatch, and it may fetch where `task.checkpoint_fetch` is on. Carrying the leader's grant in
   the probe lets the target check the grant and its own policy before it fetches anything, without trusting the hub (agora-ac's P1,
   ADR-0020).

## 1. The message

In `team.proto`, after `TeamLeaderGive`:

```proto
// t-3205 S11 (ADR-0156 slice 3, capability team.move_on_quota.target.v1): a hand-on the leader of a shared project made under the owner's
// grant holding `move_on_quota`, carried by the hub in `TaskCheckpointProbe.leader_transfer` and `TaskDispatch.leader_transfer`. The
// target's node checks it without trusting the carrier: the owner's signature against its own trusted devices, the grant and version
// against the team statement it kept, `move_on_quota` in the grant, the stamped run against the grant's bound run, the expiry by its own
// clock, and its own `team.leader_give` policy, before it looks for the checkpoint, fetches or claims anything.
message TeamLeaderTransfer {
  uint64 team_version = 1;
  bytes from_run_id = 2; // Exactly 16 bytes: the leader's run that handed the task on, stamped by its node.
  TeamGrant grant = 3;
  string task_id = 4; // The task handed on.
  uint64 replace_claim_revision = 5; // The holder's claim it replaces, as the hub read it: never zero. Compared again at the claim.
  bytes transfer_id = 6; // 16 bytes, not all zero: the leader's transfer id (the call's own, or one the hub picked and answered with).
}
```

## 2. The two fields

In `commands.proto`, `TaskDispatch`, after `leader_give = 8`:

```proto
  // t-3205 S11 (capability team.move_on_quota.target.v1): the leader's hand-on of a shared-board task at its holder's checkpoint, set
  // only by the hub, beside `dispatch_ref` (the hub's transfer reference); absent otherwise. A dispatch that carries it with
  // `leader_give`, with a non-zero `replace_claim_revision`, without `dispatch_ref`, or with a `task_id` other than its own, is refused.
  TeamLeaderTransfer leader_transfer = 9;
```

In `commands.proto`, `TaskCheckpointProbe`, after `agent_id = 3`:

```proto
  // t-3205 S11: the leader's hand-on this probe is for; absent for the owner's. A node checks it as for the dispatch (and its own
  // `team.leader_give` policy) before it looks in the checkout or fetches; one it refuses is answered with the refusal, never a check.
  TeamLeaderTransfer leader_transfer = 4;
```

A client's `TaskDispatch` with `leader_transfer` set is refused at the hub (`auth.forbidden`), as a client's `leader_give` is; a
client's `TaskCheckpointProbe` is refused already (S1).

## 3. The capability

`team.move_on_quota.target.v1` (`handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1`):

- **A node offers it** while its mesh writes teams and its `team.leader_give` policy is not `off` (D3). Having offered it is never
  trusted: the node reads its policy again at each probe and each dispatch (agora-ac's P1), and refuses with `team.grant_refused`
  `reason` `policy` when it is `off`, or `same_machine` for a leader of another machine.
- **The hub agrees it** from S11b, and sends a leader's probe and dispatch only to a target whose link agreed it; any other target is
  `protocol.capability_missing` (`capability` `team.move_on_quota.target.v1`), nothing sent. A 0.3.58 or S8-only node never gets one.
- **The leader's node** lists `task_transfer` on a shared project only from the statement it kept (leader == itself, `move_on_quota`,
  unexpired) while its own hub link agreed the word.
- It is not published to windows (the list stays at 16). The window offers `move_on_quota` on the shared board by the hub's own
  `team.move_on_quota.v1` in its `Welcome` (S11c).

## 4. What each side checks (the build steps, for the review of the shape)

- **The hub (S11b)**, before the probe: the `task_give` checks in their order (joining, condition B, expiry, the grant's actions), with
  `move_on_quota` in place of `give`; the target running in the project, not the holder and not the leader's own bound run; the task on
  the board and claimed at `replace_claim_revision`; the word above; then the rates shared with the leader's gives (1 a second per
  leader, 30 a minute per project), the probe counting once. Then `transfer_ready` under the lock, the probe, `issue_transfer`, the
  dispatch, and at the claim the grant again by its version and expiry (the 5 s expiry sweep can run in between).
- **Receipts (agora-ac's P3):** a leader's transfer is keyed by (the grant's bound leader run, `transfer_id`) and bound to (task,
  replaced revision, target and its run, grant version); the same id with anything else is `task.transfer_reused`. Leader ids and the
  owner's are kept apart, so a leader's id never answers with an owner's receipt or the other way round.
- **The target (S11a)**, at the probe and the dispatch: S8's grant checks (kept bytes and version, a trusted signer, unexpired, the bound
  run; a leader of this machine runs that run now) with `move_on_quota` required (never `give`), `include_skip_permissions` for a target
  that acts without asking, its policy by where the leader runs, the ADR-0041 gate at the dispatch, `task_id` and the shared project
  equal to the grant's; then the claim under the hub's reference as S8b. A prompt not typed when the kept grant ends or expires is
  withdrawn and the task given back (as S7's `drop_if_grant_gone`, against the kept statement; an owner's Remove ends the grant at a
  newer version, which is what the target compares).
- **Facts only the hub has** (the holder's leases, the leader's run being live) stay the writer's checks, as in S8b; T119 says so.

## 5. The record (D2)

`TaskTransferRecord.by` = `leader:<node>/<agent>` (the shared board's agent form), `for_owner` = the user id of the owner whose device
signed the grant, as the hub keeps it. Both fields exist (S1); nothing changes in their shape. The acceptance notice names both
("<leader> under <owner>'s permission"), so the owner never reads it as their own move. A scoped window gets `last_transfer` redacted as
for the owner's transfer (the S1 condition), with a test in S11b.

## 6. Error codes

All exist:

- `team.not_leader`, `team.grant_expired`, `team.grant_refused` (`reason` `version`, `signature` or `policy`);
- `task.transfer_reused`, `task.checkpoint_unreachable`, `task.checkpoint_missing`, `task.not_found`, `task.not_open`;
- `mesh.recipient_unknown` (`to`), `mesh.rate_limited`;
- `protocol.capability_missing`, `protocol.invalid_message` (`field` `leader_transfer`), `auth.forbidden`.

## 7. Fixtures

New, under `schema/fixtures/team-leader-transfer/`, beside `team-grant-supplement/`:

- `agora.v1.TeamLeaderTransfer.json` and `.bin`;
- `agora.v1.TaskDispatch.leader_transfer.json` and `.bin`, with `dispatch_ref` set;
- `agora.v1.TaskCheckpointProbe.leader_transfer.json` and `.bin`.

No published fixture is edited.

## 8. Threat model

T119 gains:

- the leader's probe and dispatch carry the owner's grant, and the target checks it and its own policy before any fetch;
- the hub-only facts (the holder's leases, the leader's run being live);
- the residual of a policy changed after the link opened is closed by the re-read at each probe and dispatch (S12 turns the policy
  `off` after the link opened and expects a refusal at both);
- a hub that replays a valid `TeamLeaderTransfer` to another target gains no reach: it can already make the owner's transfer, and
  the target still checks the grant's scope, the run and the expiry;
- an older node ignores probe field 4 and would take the probe as the owner's, so the hub sends the probe and the dispatch only to a
  target that agreed `team.move_on_quota.target.v1` (S11b tests that a target without it gets `protocol.capability_missing` and
  nothing is sent, the probe included).

T118 says a leader's hand-on on the shared board is bounded by the same grant, rates and policy as its gives.
