# t-3205 plan: a task handed on at a checkpoint (ADR-0156 slice 3, decision 9 and 10; t-2156)

agent-193, 2026-12-06. For agora-ac's review before any code; the schema step is for agent-191's slot. Facts are from main 2f615a9bb.

## What exists and what does not

- **The hub's board** (a project the hub writes) already has what decision 9 leans on:
  - a claim revision: the projection's `TaskView.board_revision`, the hub seq of the task's last write
    (`crates/agora-hub/src/projection.rs:334`, `:1969`), read by `TaskRead` (`hub/task_history.rs:105`);
  - Take back at that revision, owner only (`TaskTakeBack` 183, `task_history.rs:160`, `release_shared_claim`), with history kind
    `TAKEN_BACK`;
  - a replacement Give (`TaskDispatch.replace_claim_revision` = 7, `hub/boards.rs:637`) that hands the old holder's newest note to the
    target as earlier notes in their own untrusted block (`boards.rs:771`, `agora-mesh/src/dispatch.rs:126-150`).
- **A node's own board** (a project kept on one machine whose team or Review is there, ADR-0155) has much less:
  - only `Row.assignment_revision` (`mesh_server/local_board.rs:117`, set on an Assign);
  - no history, no Take back, no checkpoint;
  - a dispatch with `replace_claim_revision` is refused `board.unavailable` (`mesh_server/server.rs:1476`, `control/actions.rs:110`).
  The one-machine leader grant (t-2128) acts **only here**: `leader_task_dispatch` gives an open task on the node's own board
  (`control/team.rs:185`).
- **Leases** are keyed by holder agent, not by run (`agora-core/src/lease.rs:25`, `broker.rs:513`). A new run re-registers and
  `unregister` drops the agent's batches (`broker.rs:1107`), so "the holder's run holds no lease" is checked as "the holder agent holds
  no live lease in the project", with the run checked against the supervisor (implementation note 2).
- **Git**: no code runs `git fetch`, `cat-file -e` or `merge-base`. There are hardened helpers (`agora-node/src/git.rs`: `hardened()` :104,
  `plain_hardened` :1055 with `GIT_TERMINAL_PROMPT=0`, `rev-parse --verify --end-of-options` in `task_position` :1354). A reachability
  fetch is new code, and it is network git under the node's own policy (note 3).
- **Advice and notices** (slice 2, t-2155) are on main: `quota_view.rs`, `route_advice.rs` (`holder_plan`, `holder_leases`),
  `quota_notices.rs`. Nothing turns them into a move.
- **`handoff`** ignores its release and claim results (`broker.rs:2905-2910`): not a base, as the ADR says.
- **Name clash**: "checkpoint" already names the hub board's in-memory snapshot (`board/mod.rs:198`, `Boards::checkpoint`). Code uses
  `TaskCheckpoint` / `task_checkpoint` for the record, never a bare `checkpoint`.

## The schema step (S1): the approved slice-3 shape, made exact

ADR-0156 was accepted with "all three slices and their additive schema" (Consequences, slice 3: `TaskCheckpoint` with its reachability
check, `TaskTransfer { task_id, transfer_id, claim_revision, target }` and its result, and the `move_on_quota` grant action). S1 makes
that exact and lands inert, like t-2128 S1. Numbers are the next free ones on main and are re-scanned when the slot is taken.

- `TaskCheckpoint { string summary = 1; repeated string commits = 2; string branch = 3; repeated string paths = 4;
  uint64 claim_revision = 5; uint64 written_at_ms = 6; string holder_agent_id = 7; bool leases_released = 8;
  TaskCheckpointCheck check = 9; }`.
  - `commits` are 40- or 64-hex object names, at most 16.
  - `branch` follows git's ref name rule, at most 200 bytes, with no `..` and no leading `-`.
  - `paths` are project-relative, at most 64.
  - `summary` is bounded untrusted text, at most 2048 bytes, like a report.
- `TaskCheckpointCheck { string node_id = 1; uint64 checked_at_ms = 2; TaskCheckpointReach reach = 3; string missing = 4; }`.
  `TaskCheckpointReach` is `UNSPECIFIED / REACHABLE / NOT_REACHABLE / NOT_CHECKED`, and `missing` names the first absent commit or
  branch. Only a node writes it, never the holder (decision 9: "the target's machine has checked").
- **The reachability probe** (agora-ac P1): `CommandRequest task_checkpoint_probe` (next free after `task_transfer`, 200 on today's
  main): `TaskCheckpointProbe { project_id = 1; TaskCheckpoint checkpoint = 2; string agent_id = 3; }`, sent by the hub to the target's
  node, which looks in that agent's checkout. It is answered with `CommandOk task_checkpoint_check` (next free) carrying the
  `TaskCheckpointCheck`. S8 uses it; it is in S1, so S8 needs no second schema step.
- **Carried:**
  - `LocalTaskBoardRow.checkpoint` = 9: the window shows a node board's checkpoint.
  - `LocalTaskBoardRow.last_transfer` = 10 (agora-ac's answer 2): `TaskTransferRecord { string by = 1; string for_owner = 2;
    string from_agent_id = 3; string to_agent_id = 4; uint64 at_ms = 5; uint64 claim_revision = 6; }`, the last transfer only, for
    "moved by" and the audit. A full history list on a node's board waits until a window needs it.
  - `TaskSnapshot.checkpoint` = 15 and `TaskSnapshot.last_transfer` = 16: the hub's board and a node board's rows in a snapshot.
  - The hub's board announces a changed checkpoint with its own event, `Event task_checkpoint_changed` = 127:
    `TaskCheckpointChanged { project_id = 1; task_id = 2; TaskCheckpoint checkpoint = 3; }`, absent when cleared. It is hub-written
    (a node's copy is refused), owner-only in scope until S8. It replaced a `TaskChanged.checkpoint` field, which every `TaskChanged`
    literal would have carried.
  - `TaskTakeBack.local_board_node_id` = 4: S6's Take back on a node's board. Until then the hub answers it with
    `capability_missing`.
  - `TaskHistoryKind` `CHECKPOINT` = 14 and `TRANSFERRED` = 15: the hub's history. On a node's board the transfer is recorded in
    `holders` and the row's checkpoint; see question 2.
- `CommandRequest task_transfer` (next free, 199 on today's main): `TaskTransfer { project_id = 1; task_id = 2; bytes transfer_id = 3;
  uint64 claim_revision = 4; TeamAgentIdentity target = 5; bytes target_run_id = 6; string local_board_node_id = 7; }`. `transfer_id`
  is 16 random bytes. The answer is `CommandOk task_transfer` (next free): `TaskTransferResult { uint64 claim_revision = 1;
  bool replayed = 2; TaskCheckpoint checkpoint = 3; }`.
- `move_on_quota` joins `agora_protocol::team_grant::ACTIONS` (sorted: `create, give, move_on_quota, take_back_stale`). It is never in
  `DEFAULT_ACTIONS`. The signed bytes already join actions with ",", so the domain is unchanged. A new vector in its own file,
  `schema/fixtures/signing/team-grant-v1-move-on-quota.json`, covers a grant that holds it (a published fixture file is never edited). An older node refuses a grant naming it as an unknown
  action (`actions_ok`), which fails closed.
- **Capability** `task.transfer.v1` (node and hub), reserved on both sides; nobody offers it in S1.
- **Error codes** (en/tr words, `error-codes.md`, the error-code test):
  - `task.checkpoint_missing` (no checkpoint at this claim revision);
  - `task.checkpoint_unreachable` {missing};
  - `task.leases_held` {paths};
  - `task.transfer_reused` (the same id with other content).
  A stale revision is the existing `protocol.invalid_message field=claim_revision`, with the current revision as a parameter, as
  Take back answers.
- **The mesh tools are not schema**: `task_checkpoint { task_id, summary, commits?, branch?, paths? }` for the holder, and
  `task_transfer { task_id, to, transfer_id? }` for a leader that holds `move_on_quota`.
- **Docs**: the threat-model row (note 5's transfer race, closed by the claim revision and the transfer id; a forged checkpoint, closed
  because only a node writes the check; the fetch, closed by policy and the checkout's own credentials), protocol.md's section, and
  golden fixtures as new files only.

## Where each rule runs, and what it rests on

| Rule (decision 9, 10) | Where | Rests on |
| --- | --- | --- |
| Only the holder's current run writes the checkpoint, at the current claim revision | the board's writer (node: its own board; hub: through the run's node, `from_run_id` stamped) | the node's stamp of the calling run; the writer's revision |
| The checkpoint is reachable | the **target's** node: each commit `rev-parse --verify --end-of-options <sha>^{commit}` in the target's checkout; the branch `show-ref`; a fetch of the configured remote only under its policy (question 3), no retry | the target node's own git, hardened; the checkout's own credentials |
| The holder's leases are released | the board's writer, at the transfer | the broker's live leases for the holder agent in the project (note 2) |
| Compare the claim revision, end the claim, claim for the target, record, queue the prompt: one transaction | the board's writer (node board: one store commit under `local_boards`; hub board: one projection write, store before answer) | the writer's own record |
| Exact retry | the writer: the same transfer id with the same content gives the first result (`replayed`); with other content `task.transfer_reused`; receipts kept with the board, at most 16 per task, durable before the answer | a content digest over (task, claim revision, target identity, target run, checkpoint digest) |
| A leader may transfer only with `move_on_quota` in force, to an eligible target (same project, live run, policy `team.leader_give`, not skip-permissions unless granted) | the writer (one machine: the node, as t-2128 S3 checks Give) | t-2128's grant checks, C1 (no trust renewal at a check) |
| The holder cannot yield: recovery is the owner's (Take back at the current revision; leases end with the run or the owner's release) | as today on the hub's board; **new on a node's board** (S6) | the owner's session; a leader never takes back or releases |
| What never moves: conversation, session file, tokens, account, uncommitted files | nothing reads or carries them; the target starts in its own checkout from the refs | by construction; the prompt says the rest may be uncommitted on the source |
| The old holder after a transfer (agora-ac P2) | the writer: a fixed-text notice to the old holder (the task moved, its claim ended); its later `task_checkpoint`, `task_complete`, `task_release` and `handoff` on that task are refused at the old revision | the writer's revision; the notice is the writer's, never the holder's words |
| Same checkout (agora-ac P3) | the writer: when the target's workspace or checkout path is the holder's, the target's prompt says the holder's uncommitted files are in that checkout too; advice already ranks the same checkout first | the node's own workspace record |
| The checkpoint in the target's prompt (agora-ac P5) | the whole checkpoint, summary and refs alike, inside `build_prompt_with_note`'s own untrusted block, as the hub's replacement Give does | `agora-mesh/src/dispatch.rs` |

## Steps (each about an hour or less, drafted in my export, red-first test named)

**Group A: no supplement needed** (one machine, plus the owner's transfer on the hub's board):

- **S1 schema, inert** (the schema slot, alone). As above. Red first: the vectors, the fixtures, `actions_ok` with `move_on_quota`, and
  that hub and node refuse `task_transfer` with `protocol.capability_missing`.
- **S2 core rules, pure** (`agora-core`):
  - `TaskCheckpoint` validation (refs, branch rule, bounds) and the transfer digest;
  - a receipt table (insert, replay, reused, cap 16) and `GrantAction::MoveOnQuota`.
  Red first: unit tests for every bound, for replay and reused, and for the sorted action list.
- **S3 node board: the checkpoint.**
  - The holder's `task_checkpoint` on a node-board task: the stamped run must be the current owner's, at its `assignment_revision`.
  - It is kept in `Row.task_checkpoint` (store version bump, the old version still read) and sent in `LocalTaskBoardRow.checkpoint`.
  - A later claim change clears it (a checkpoint is pinned to its revision).
  Red first: another agent's checkpoint is refused, a stale revision is refused, and a checkpoint survives a restart.
- **S4 node: reachability check and leases.**
  - `git::checkpoint_reach(checkout, commits, branch)`: read only, from what the checkout holds (`rev-parse --verify --quiet
    --end-of-options <sha>^{commit}`, the branch under `refs/heads/` or a named remote's `refs/remotes/<remote>/`), with
    `GIT_NO_LAZY_FETCH` and one 3 s deadline. The commits are checked as 40/64 hex and the branch through `git check-ref-format --branch`
    before any git call.
  - `holder_leases_released(project, holder)` from the broker: the holder agent holds no live lease anywhere in the project (agora-ac's
    answer 5; narrowing it to the checkpoint's paths is a follow-up if it blocks real use).
  - **S4b, the fetch** (agora-ac P4), only when the node's key `task.checkpoint_fetch = on` (default `off`, answer 3): `hardened()` plus
    `protocol.allow=never` with only `https` and `ssh` allowed (no `ext::`, no `file::`), `--no-recurse-submodules`, `--no-tags`, no
    hooks, the 3 s deadline, only the branch's configured remote, fetched into `refs/agora/checkpoint/<task>` or `FETCH_HEAD` only, so
    the person's refs never move. A failed fetch is `NOT_REACHABLE`, with no retry (note 3).
  Red first: a temp repo with a missing commit is `NOT_REACHABLE` and names it; a blob is not a commit; a present one is `REACHABLE`; a
  remote's branch counts only under a remote the checkout names; a held lease is refused; with the key off nothing is fetched.
  - S4b built (agent-193, 2026-12-06): `git::checkpoint_look` (`git/checkpoint_fetch.rs`) on both transfers' look. Three things the
    plan did not say: the fetch goes by the remote's URL, not its name (fetching by name with an explicit refspec still moves
    `refs/remotes/<remote>/<branch>`, measured with git 2.53); "the branch's configured remote" falls back to the checkout's only
    remote, since the target's checkout usually lacks the holder's branch; and the checkout's own config is read first (scopes
    `local`, `worktree`) and a key that runs a program or changes how git connects stops the fetch, as filter drivers are read. The
    private ref counts as the branch only right after a fetch that succeeded. The bound (6 a minute per project) sits at the fetch,
    so the owner's and the leader's transfers share it. The hub's probe (`task_checkpoint_probe`) stays read only, so a hub never
    makes a node fetch (agora-ac N1); wiring it to the look is a separate decision for S8b 2b. agora-ac F1: `fetch.*`,
    `transfer.*` and `bundle.*` in the checkout's config also stop the fetch, and it passes `-c fetch.bundleURI=` (that key makes
    git copy in a local file before it connects). Residual (threat model T119): the remote's URL is the checkout's, which an
    agent may write.
- **S5 node board: the transfer transaction (owner first).**
  - `TaskTransfer` with `local_board_node_id` = this node, from the owner's session (the hub routes it as `TeamRoleSet` is routed).
  - Order: check (S4) with the target in this node's checkout; compare `assignment_revision`; receipt; end the claim; claim for the
    target's run; holders and `last_transfer`; clear the checkpoint; one store commit; then queue the target's dispatch with the
    checkpoint in its own untrusted block (`build_prompt_with_note`), plus the fixed lines that uncommitted work may remain on the source
    and, when the target shares the holder's checkout, that the holder's uncommitted files are there too (P3).
  - The old holder gets the fixed-text notice, and its later `task_checkpoint`, `task_complete`, `task_release` and `handoff` on the
    task are refused at the old revision (P2).
  Red first: a stale revision, reused id, unreachable checkpoint and held lease are each refused and change nothing; a good transfer
  replays; the old holder's `task_complete` after it is refused.
- **S6 node board: the owner's Take back** (decision 9's recovery where a node's board has none): Take back at `assignment_revision`, the
  same answer shape as the hub's `TaskTakeBack`, with `local_board_node_id`. Red first: a leader and a member are refused; a stale
  revision is refused.
  - Built (agent-193, 2026-12-06). Gap found while building it: a client learns a node board's `assignment_revision` only from the
    card's checkpoint or last transfer, and a stale refusal does not say the current one, so Take back's main case (a holder that
    cannot yield, often without a checkpoint) needs the revision on the row. Proposed as **S6b**, a schema step:
    `LocalTaskBoardRow.claim_revision` (11) and `TaskSnapshot.claim_revision` (17), set while the card is claimed (agora-ac: no
    objection). It comes before the window offers Take back on a node board (S9).
  - S6b built (agent-193, 2026-12-06, the maintainer's schema OK "Evet, A", f5a549a6b): the node fills `claim_revision` from the
    card's assignment revision while it is claimed (0 when open, in Review, done, or claimed before revisions were kept); the hub
    carries it into the window's card and the TUI into its overflow cards.
- **S7 the leader's `move_on_quota` on a one-machine project.**
  - `task_transfer` is listed only to the leader's bound run under a grant in force holding `move_on_quota` (as `task_give` is,
    t-2128 S3).
  - The node checks S5's rules plus t-2128's give rules (policy, rates, skip-permissions) and the grant again after the transfer
    (t-2128's `drop_if_grant_gone` lesson).
  - `last_transfer` says "moved by <leader> for <owner>". There is no plan-state precondition (answer 1): the owner's grant is the
    consent.
  Red first: no grant, a grant without `move_on_quota`, a target in another project, and an unreachable checkpoint are each refused;
  one transfer works.
  - Built (agent-193, 2026-12-06) as the mesh tool `task_transfer { task_id, to, claim_revision?, transfer_id? }`: the node picks the
    transfer id (unless the call names one) and the claim revision and answers both; a call naming its own id is safe to repeat,
    and a plain repeat after a lost answer is refused once the task moved (agora-ac N1). Two changes from
    the line above: on a node's own board the record says `leader:<agent>` with an empty `for_owner`, because a node knows the owner's
    signing device, not their user id; and the unreachable checkpoint is S5's writer test (`transfer_bound`), the live move S10's.
- **S8 the hub's board: checkpoint and owner's transfer.**
  - The holder's checkpoint through a `BoardCall` (stamped `from_run_id`).
  - `TaskTransfer` without `local_board_node_id` as one hub transaction: compare `board_revision`, receipt, `release_shared_claim`
    plus claim, history `TRANSFERRED` (with the holder's plan state when the hub knows it, answer 1), then the target's dispatch with
    the checkpoint note, and P2's notice and refusals for the old holder.
  - It first asks the target's node for the reachability check with S1's `task_checkpoint_probe`. The supplement is not needed,
    because the owner acts, not a leader.
  Red first: stale, reused, unreachable and held leases each change nothing; one replay.
- **S9 CLI and window.**
  - `agora task checkpoint` (read) and `agora task transfer TASK --to NODE/AGENT [--id HEX]` (owner).
  - The task card's details show the checkpoint and its check, with **Hand on at checkpoint…** for the owner, and the confirmation
    names the target, the refs and what stays behind.
  - The Team tab's grant controls get `move_on_quota` once the window's grant step exists (t-2128 S5 window, needs supplement
    item 1 for display).
  - en/tr words, screens in both themes, visual regression.
  - agora-ac N1 (S5 review): from S5 the hub agrees on `task.transfer.v1` while only node boards take transfers (the shared board and
    the probe answer `capability_missing`). The window offers **Hand on** by the board kind, never by the hub's agreement alone, and
    shows the shared board's refusal as an unavailable action.
- **S10 one-machine acceptance** (e2e, fake agents):
  - the leader's transfer is refused with no pushed commit, then succeeds after a commit;
  - replay, reused id and a stale revision;
  - the owner's Take back on a node board;
  - the target's prompt carries the summary and refs as earlier notes;
  - no captured byte holds an account id or label.

**Group B: needs t-2128's supplement** (cross-machine leader gives, hub grants):

- **S11 the leader's `move_on_quota` on a shared project**, on the hub's board. It needs the hub to keep grants (t-2128 S7), the carriage
  of team statements to nodes, and C2's version memory on the receiving node. The target's node checks the grant without trusting the
  carrier, as `TaskDispatch.leader_give` (supplement item 3) does for a give.
- **S12 the acceptance flow's step 9 across machines** (A to C), docs (`mesh-tools.md` `task_checkpoint`/`task_transfer`, the skill's
  section).

## agora-ac's review (2026-12-06): sound, build Group A in this order with P1 to P5 in the plan

P1 to P5 are folded in above: the probe arms in S1 (P1), the old holder's notice and refusals (P2), the same-checkout lines (P3), the
fetch's hardening (P4), and the checkpoint inside its own untrusted block (P5). The answers to the questions below are: 1, no plan-state
precondition (record the holder's plan state in the history when the writer knows it); 2, one bounded `last_transfer` on
`LocalTaskBoardRow`, not a history list; 3, the fetch key defaults to `off`; 4, the owner transfers too, built first; 5, the whole
project for the holder agent's leases.

## agora-ac's review of S1 (2026-12-06): OK, with conditions for the steps that fill the new fields

- A client's `TaskCheckpointProbe` is refused with `auth.forbidden` whatever its role (built in S1): only the hub sends one, so S8 can
  never turn a client's into a forward.
- **Window-boundary redaction** (S3's window side, S5, S8): where the hub sets `TaskSnapshot.owner_redacted` for a scoped window that may
  not see the holder, it also blanks `checkpoint.holder_agent_id` and `last_transfer`'s `from_agent_id`, `to_agent_id` and `for_owner`;
  the same for `LocalTaskBoardRow` on its way to scoped windows. A scope test comes with the first step that fills them.
- The summary is untrusted holder text: the window and the TUI show it as plain text; the writer bounds it at 2048 bytes.
- A probe can start a fetch when `task.checkpoint_fetch` is on: the node bounds the probes it runs per agent or project (S4b, S8), as a
  hub could otherwise loop them.

## Questions for the reviewer (answered above)

1. **Plan state as a precondition.** Should the leader's `move_on_quota` require the holder's route to be `low`, `critical` or
   `exhausted`? On a node's board the node does not judge route states (the hub does). I recommend no plan-state precondition: the grant
   action is the owner's consent, the advice is read only, and the checkpoint rules carry the safety. The transfer's history line records
   the holder's plan state when the writer knows it.
2. **History on a node's board.** Is the row's checkpoint plus `holders` enough, or do you want a bounded history list on the node's row
   (with a `LocalTaskBoardRow` field) so the window shows "moved by" the way the hub's history does?
3. **The fetch policy.** A new node key `task.checkpoint_fetch = off | on`, default `off`? With it off the check reads only what the
   target's checkout already has, so a one-machine transfer whose commit is local still works, and a commit only on the remote is
   `NOT_REACHABLE`. Or default `on`, since it uses only the checkout's own credentials and prompts are off?
4. **The owner's transfer.** Decision 9 names the leader. I read the owner as allowed the same transfer (it is a safer form of Take back
   plus Give), which is why S5 and S8 build it first. Agree?
5. **Leases.** Is "the holder agent holds no live lease in the project" the reading of note 2 you want, or only no lease on the
   checkpoint's `paths`?
