# t-2128 plan: the leader's grant (ADR-0155 slice 2, option (a))

agent-193, 2026-12-06. For agora-ac's review before any code; the schema split is for agent-191 and the maintainer.

## What exists and what does not

- Slice 1 is on main: the team writer on a node's board (`crates/agora-node/src/mesh_server/team_writer.rs`, `local_board/teams.rs`),
  the hub's writer for shared projects (t-2931), the team tools (t-2979, 820e91a76), review independence (`broker/team.rs`
  `may_review`).
- A node verifies owner-device signatures in `crates/agora-node/src/grants.rs` (`quota_group_action` is the precedent: trusted owner
  devices, a window on the signing time, nonce memory).
- A node's dispatch is `control/actions.rs` `task_dispatch`: it checks the agent runs in the project, reads `skips_permissions_now`, and a
  terminal agent's give can wait in `task_dispatch` as a `Held` prompt (one slot). That held slot is where a "leader changed" drop acts.
- `BoardCall.from_run_id` already carries a node-stamped run for `task_take_next` and `task_claim`.
- **Missing:** any hub-to-node path for team statements. The hub only receives a node's `TeamChanged` and sends teams to windows. My
  t-2979 follow-up says the same for the team tools: a node holds no team of a shared project.

## Schema: the approved part, and a supplement that needs the maintainer

**Approved (ADR-0155 Consequences, slice 2), step S1, landed inert:**

- `CommandRequest` `team_grant_set` = 190: `TeamGrantSet { project_id = 1; expected_team_version = 2; oneof change { TeamGrant grant = 3;
  bool end = 4; } }`, answered with the existing `CommandOk.team` (86).
- `TeamGrant { project_id = 1; TeamAgentIdentity leader = 2; bytes bound_run_id = 3; uint64 team_version = 4; repeated string actions = 5;
  bool include_skip_permissions = 6; uint64 issued_at_ms = 7; uint64 expires_at_ms = 8; string nonce = 9; string signer_device_id = 10;
  bytes signature = 11; }`. `actions` are `give`, `create`, `take_back_stale`: sorted, no repeats, at least one. `team_version` is the
  version the grant statement itself makes (`expected + 1`). Expiry: at most 24 h after `issued_at_ms`; the window and CLI default to 4 h.
- Signing domain `agora-team-grant-v1`, the bytes in one place (`agora_protocol::team_grant`, the `F(x)` framing of `quota_share`):
  domain `\0`, then `F(project_id) F(leader.node_id) F(leader.agent_id) F(hex first_run) F(hex bound_run) F(team_version)
  F(actions joined by ",") F("1"|"0" include_skip_permissions) F(issued_at_ms) F(expires_at_ms) F(nonce) F(signer_device_id)`.
  Vectors in `schema/fixtures/signing/team-grant-v1.json`, used by Rust and (in S6) by the window.
- Capability `team.leader_give.v1` (node), in hubcli's `RESERVED_ON_BOTH_SIDES`; nobody offers it in S1. Hub and node refuse 190 with
  `protocol.capability_missing` until their build steps.
- Error codes `team.not_leader`, `team.grant_expired`, `team.grant_refused`, with their en/tr words, `error-codes.md` and the error-code
  test.
- The mesh tool `task_give` is not schema; it is listed from S4.
- The threat-model row (ADR-0155 Consequences), in S1 as the build order says. protocol.md gets the section; golden fixtures are new
  files only.

**Supplement (fields on existing messages and a new carriage), proposed for the maintainer's OK through agent-191, text with sha256:**

1. `ProjectTeam` `grant` = 5 (`TeamGrant`, the one in force; absent when none). The window shows it on the leader's row; `Snapshot.team`
   carries it as the board is scoped.
2. `TeamChanged` `grant` = 9 (a grant issued or renewed at this version) and `grant_ended` = 10 (bool: ended at this version: Remove,
   expiry seen by the writer, or a leader change). The writer's audit (decision 9).
3. `TaskDispatch` `leader_give` = 8: `TeamLeaderGive { uint64 team_version = 1; bytes from_run_id = 2; TeamGrant grant = 3; }`: a
   give made by the leader under a grant (empty for a person's dispatch). The receiving node checks it without trusting the carrier.
4. A hub-to-node carriage of team statements, so each node with an agent in a shared project holds that project's team and grant:
   proposed as a hub-to-node `CommandRequest` `team_statement` = 199 carrying `TeamChanged` (a full restatement at each Welcome that
   agreed `team.leader_give.v1`, then each change), answered `empty`. Without it, cross-machine gives (and the team tools for shared
   projects, t-2979's follow-up) cannot be built.

If the supplement is refused or waits, steps S2 to S6 still deliver the one-machine project (writer, stamper and receiver are one
node) without any of it, except the window's display of the grant (item 1).

## Where each check runs, and what it rests on

| Check (ADR-0155 point 4) | Where | Rests on |
| --- | --- | --- |
| The grant is the owner's | writer at `team_grant_set`; the receiving node at each give | owner device signature over the signed bytes, checked against the checker's own trusted owner devices (`grants.rs`) |
| Leader, bound run, project, actions, expiry, skip-permissions | as above | the signed fields |
| The calling run is the grant's bound run | writer: the run the leader's node stamped (`from_run_id`, per-agent socket, ADR-0158 admission); receiving node: the same stamp in `leader_give` | the leader's node (same machine: the receiving node itself); across machines also the hub that relays it (residual, as ADR-0119's `from_run_id`) |
| The grant is in force at the current version (no newer leader, not ended) | writer: its own team state; receiving node: the highest team version it has seen, kept on disk | writer: its own record; receiving node: statements the hub carries (a withheld statement keeps an old grant usable there until it expires: residual) |
| A grant's end | writer; nodes from the carried statement | **unsigned**: an end only narrows, so a forged end is harmless and a withheld one is the residual above |
| Not expired | writer clock; receiving node's own clock | signed `expires_at_ms`, capped at 24 h at the writer |
| Same project | writer (task's project = grant's); receiving node (the agent runs in that project, supervisor) | each side's own record |
| Not a skip-permissions agent unless granted | receiving node (`skips_permissions_now`) | its own supervisor and the signed flag |
| Machine policy `team.leader_give` (`off` / `same_machine` default / `other_machines`) | receiving node | its own policy file |
| Rates: 1 give/s per leader, 30/min per project | writer | its own counters |
| Review independence, task open and unblocked | writer (`may_review`, existing Give refusals) | its own board |
| Replacement race: a give not yet typed when a newer version arrives is dropped, the task returns open ("leader changed") | receiving node, `Held` slot | its own record |

The receiving node learns of a leader change without a new grant from the version bump of the statement that moved the leader (its
grant ended at that version). For a one-machine project, the node is the writer and sees it directly.

## Steps (each under 1 h, drafted in my export, red-first test named)

- **S1 schema, approved part, inert** (the schema slot). As listed above, plus the threat-model row and protocol.md. Red first:
  the vectors and fixture tests; hub and node refuse 190 (`capability_missing`).
- **S2 node writer, one-machine project: the grant.** `team_grant_set` routed to the board's writer node as `TeamRoleSet` is. Verify the
  signature (`grants.rs`), next version, leader and bound run equal the team's current leader binding, expiry within 24 h; keep it with
  the team in `local-task-boards.json` (durable before the answer); a leader change, unbind or Remove ends it in the same transaction;
  expiry noticed at use. Red first: a writer test that refuses a grant for a non-leader, an unbound run, an older version, a forged
  signature, and keeps a good one across a restart.
- **S3 node: `task_give` on a one-machine project.** Listed only to a connection whose run is the leader's bound run under a grant in
  force with `give`. The node stamps the run; the writer checks the table's rows; the give goes through `task_dispatch`'s claim and
  delivery (shared with a person's dispatch) with history "given by <leader> for <person>". `create` marks a task the leader's in its
  history. Policy `team.leader_give` read here (a one-machine give is `same_machine`; `off` refuses). Red first: node test of each
  refusal code and one delivered give.
- **S4 node: versions on disk and the replacement race.** The highest team version per project written durably; a `Held` give whose
  grant ended at a newer version is dropped and its task returns open, release reason "leader changed". Red first: hold a give, change
  the leader, the task is open again.
- **S5 window and CLI (needs supplement item 1 for display).** The leader's row: actions, expiry, Remove, Renew, "Leader's permission
  expired"; choose-leader's confirmation shows actions, expiry, the old leader's open gives and the machines that take gives. Signing in
  the window from the S1 vectors. CLI `agora team grant PROJECT [--actions …] [--hours N] [--include-skip-permissions] | end`.
  Screens in both themes, visual regression.
- **S6 acceptance on one machine** (fake agents, e2e-team.mjs section): grant, give, refusals, expiry, replacement drop.
- **S7 hub writer and carriage (needs the supplement).** The hub takes `team_grant_set` for a shared project, keeps the grant with its
  team, sends statements to nodes that agreed `team.leader_give.v1`, and turns a leader's `BoardCall` `task_give` (stamped
  `from_run_id`) into a `TaskDispatch` with `leader_give`. Split for review (agent-193, agora-ac's OK m-1796568450379461):
  - **S7a, built:** the hub answers a shared project's `TeamGrantSet` (shape shared with the node in
    `agora_protocol::team_grant::shape`; the owner's signature by a device registered on the hub, the hub's own check, never leaned
    on by a node; the leader proven from the view); stored with the board as the signed bytes; stated with `grant`/`grant_ended`; the
    hub's copy and the owner's snapshot hold it; the serving hub's 5 s sweep ends an expired grant (agora-ac's answer 2: expiry both
    at the hub's tick and at use, and by the receiving node's clock).
  - **S7b, built:** `team_statement` to nodes that agreed `team.leader_give.v1` and have an agent or checkout in the project, at Welcome,
    on each stored change, at a board's join or load, and to a node announcing its first agent or checkout there; the node applies C1,
    and C2 per project in `hub-teams.json` across restarts (agora-ac's addition c). A grant refused only for its signature still ends
    the grant it replaced. Protocol spec: "The machines keep the hub's statement".
  - **S7c (after S8, agent-191 and agora-ac, 2026-12-07):** the leader's `task_give` on a shared project as a `BoardCall` stamped
    `from_run_id`, as S8a stamps `task_checkpoint`; the hub takes the run only when it is live on the very node the call came in on and
    is the grant's bound run in its view, refuses an expired or ended grant at use, and gives with `leader_give` only to a target node
    that agreed on `team.leader_give.target.v1` (never a plain dispatch). Test: a node that names another machine's run.
    The hub agrees on `team.leader_give.target.v1` in this step (S8 leaves it offered, not agreed), and a node lists `task_give` on a
    shared project only where the hub agreed on it. A gated machine's `approval.grant_required` reaches the leader as a refusal it can
    name, and the window asks the person for a typing grant for that machine or project (agent-191's decision, 2026-12-07). Revised by
    agent-191 at the window step (2026-12-07): the refusal stays at the leader, which says in Team chat that the person must allow
    typing on that machine; the window's own ask is a follow-up.
  - **S7c, built** (agent-193, 2026-12-07): `hub/task_give.rs` decides under the lock (condition B, the target on a machine that agreed
    on `team.leader_give.target.v1`, an open task, the hub's rates last) and `server::node_calls::carry_leader_give` sends the
    `TaskDispatch` with `leader_give` outside it, the target machine's answer the leader's tool result; the leader's node lists and
    forwards `task_give` on a shared project from the statement it kept (`mesh_server::replies::shared_give_reply`); `agent` may name
    `machine/agent_id`. No `dispatch_ref` yet (follow-up). Protocol spec: "A leader's give on a shared board".
  - **S9, built with S7c** (2026-12-07): `crates/agora/tests/hub_dial.rs`
    `a_leader_on_one_machine_gives_a_shared_task_to_an_agent_on_another_through_the_hub`: a real hub and two real nodes; the owner's
    device registered on the hub and trusted on both; the leader named and granted through the window's commands; the target machine's
    policy `other_machines`; the give lands as the desk agent's claim on the hub's board. Manual: `mesh.md`, `team.md`.
  - **Window step, built** (agent-193, 2026-12-07; scope agent-191's OK): the hub offers `team.leader_give.v1` to the unscoped
    owner's window (`server::client::client_welcome`), so the Team tab offers **Allow the leader…** on the shared board, never
    `move_on_quota`. No web source change: `grantOffered` already reads the hub's word for a board with no writer. Proof:
    `scripts/e2e-team.mjs`'s two-machine section, where the window signs the permission, far keeps it from the hub's statement and its
    leader gives a task through the hub. Not in it (agent-191): publishing `team.leader_give.target.v1` to windows (no window reads it;
    the published list stays at 16), and the window's ask after `approval.grant_required` (follow-up).
  - **The ADR-0041 gate stays in front** (agora-ac's F1 on S8, agent-191's decision, 2026-12-07): on a machine whose signed_commands
    gates typing, a carried give also needs a live person grant covering the target; the owner's team grant does not stand in for it.
  - **S8 first** (agent-193's finding, 2026-12-07): a node of 0.3.57 offers `team.leader_give.v1` but reads no `leader_give`, so it would
    run a carried give as a person's dispatch. S8 adds the target capability and the receiving checks before any hub sends a give.
  - S8 adds the receiving node's rates per grant (agora-ac's addition a); the threat model gains the residual that a shared project's
    `BoardCall` is not leader-signed (addition b).
- **S8 receiving node across machines.** The table's receiving-node rows, policy `other_machines`. Red first: a give with a forged
  grant, an older version, an expired grant, a skip-permissions target and `same_machine` policy, each refused with its code.
- **S9 the two-machine acceptance flow** (ADR-0155 acceptance steps 2, 3 and 5), docs (`mesh-tools.md` `task_give`, the skill's role
  section).

## agora-ac's review (2026-12-06): OK to start S1, with two conditions

- **C1, no trust renewal at a check.** Only the owner's own act (the writer's `team_grant_set`) may renew the signer device's trust.
  Every later check (the writer at a leader action, the receiving node at a give, a statement at a Welcome) uses the non-renewing
  `approvals.vouches()` after `trust_generation()`, never `verify_device`. A test like t-2937's
  `an_expired_folder_signature_never_renews_an_endorsed_devices_trust`.
- **C2, a node remembers ends.** Next to the highest team version per project, the node keeps durably the newest grant version it saw
  and the version at which the last grant ended. A grant is in force only if its `team_version` equals the newest grant version and is
  greater than the last end version. A renewal raises the newest version, an end or leader change raises the end version, and a full
  restatement can lower neither. So a hub cannot bring back an ended grant by a restatement or a stamped give; the residual stays a
  never-seen end, bounded by the expiry.
- Answers: an unsigned end, yes (it bumps the version and raises the end version). The grant is good at later versions until a
  statement ends it (no re-signing at every team change). The carriage as a new hub-to-node command, sent only to nodes with an agent
  or checkout in the project, refused below the kept version and for a grant failing C2.
- Notes: the signed project id is the folded one (`fold_project_id`); the receiving node checks the 24 h cap and `issued_at_ms` against
  its own clock (with skew) itself; protocol.md names the signer rule (a trusted owner device, as `quota_group_action`; whether a
  limited or endorsed device may sign); `ProjectTeam.grant` is scoped like `first_run_id` (signature, nonce, signer owner-only) and never
  in the team tools' answers; in S4 a held give is also dropped ("leader changed") when its grant expires before it is typed.

## Questions for the reviewer (answered above)

1. Is an unsigned grant end acceptable (it only narrows)?
2. Binding the grant to `team_version` = the grant's own statement, and accepting a give at any later version while no statement ended
   it: is that the reading of point 4 you want, or must every later team change re-sign the grant?
3. Supplement item 4: a new hub-to-node command, or would you carry statements another way?
