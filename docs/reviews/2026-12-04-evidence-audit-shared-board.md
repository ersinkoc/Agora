# Evidence audit of 2026-12-04: the team-scoped shared board (ADR-0049 Amendment B, ADR-0148)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was assigned by blackview/agent-113, who ruled on the claims before they were checked. It was read by blackview/agent-182,
which wrote none of the scope's files. agent-169 wrote them (t-945, t-942).

## Method

As in `2026-12-04-evidence-audit-replication.md`: a finding counts only with a runnable proof on unmodified `main` that prints
`CONTROL OK` and then `PROBLEM CONFIRMED`, twice. No hub code was changed while reading. This round reached no proof: every claim holds by
reading, and each one names the existing test or code path that holds it.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| t-945 / ADR-0049 B (0b17fb494) and t-942 / ADR-0148 (14342cfc6, 36234ee3a): `dispatch.rs` `route`, `scope.rs` (`command_allowed`, `has_shared_project`, `shared_agent_visible`, `admit`, `filter_view`), `hub/task_history.rs`, `hub/tasks.rs` `task_review_read`, `hub/boards.rs` (`board_edit`, the replacement check and `claim_revision` in `board_call`, `dispatch_provenance`), `dispatch_ref.rs`, `board/mod.rs` (`edit_board`, `take_back`, the stored `next`), the projection's board rows | agent-182, independent | A person never reads or edits a board, task, history row or owner outside a project they hold; a Give needs a grant on the target machine and the agent's exact project; a stale claim revision never overwrites; owner-only actions refuse members | No finding |

## Claims checked that hold

- **Reads need the project (C1).** `TaskRead` and `TaskReviewRead` pass `route` only for an unscoped owner or a scoped member or
  viewer, and `has_shared_project` needs a grant for the folded project on some machine. The handlers check again before the lock and
  before any lookup, so an existing and a missing task get the same `auth.forbidden` after the same work. A scoped window gets no board
  event (`admit`), and its snapshot and overflow are built from a cut with no tasks, archived tasks, reviews or Review projects. Only a
  `TaskDispatched` about an agent the person can see passes. `/api/audit` is the owner's only. Tests: `dispatch.rs`
  `shared_board_reads_require_the_project_and_writes_keep_their_role_limits`, `task_history.rs`
  `history_read_and_stale_failed_dispatch_are_guarded`, `hub/tests.rs`
  `review_persists_reports_blocks_dependencies_and_refuses_a_stale_decision`.
- **Agents outside the person's machines are blanked (C2).** Every history row names agents by their hub-wide key. `task_read`
  blanks an agent, and the row's text with it, unless the person holds the project on that agent's machine; a key with no machine part
  is blanked too. A scoped read gets claim revision 0. A report whose reporter is hidden comes back empty, and so does any report
  revision other than the current one. Tests: as above, with the giver, receiver and other-project scopes in `review_persists_...`.
- **Owner-only actions refuse everyone else (C3).** `BoardEdit`, `TaskTakeBack`, `TaskDispatch` with a claim revision to replace,
  `TaskReviewDecide`, and the pickup settings and marks need an owner session limited to no project. They are refused in `route`, before
  any board call, with an audit row. No other way does them: `TaskUpdate` reaches a machine only for a granted project, and the node
  refuses it as an unknown command; agents reach the board only through the node's board tools, which hold no edit and no take-back;
  no web route reaches the board. Tests: `dispatch.rs` `board_edit_is_only_for_an_unscoped_owner_on_the_hub`,
  `shared_board_reads_require_...`, `review_commands_stay_at_the_hub_and_decisions_require_an_owner`.
- **A Give is checked on the target machine (C4).** A member's `TaskDispatch` needs a grant for the folded project on `target_node`
  and the agent, named on that machine, in exactly that folded project. A member never sends a revision to replace, and a replace
  argument on a reference issued without one is refused. A dispatch reference binds the person, machine, folded project, task and
  agent, and is used once, under the hub's lock. Test: `scope.rs`
  `dispatch_requires_the_agent_to_belong_to_the_board_project_on_its_machine`.
- **A stale claim revision never overwrites (C5).** A task's claim revision is the sequence number of the hub's last `TaskChanged`
  for it, and a machine's own `TaskChanged` cannot replace a row of the hub's board (`shadows_local_task`). Take-back and replacement
  compare it under the hub's lock, 0 never matches, and the board takes back only a claimed task. Every change of a claim writes a
  `TaskChanged`, so the revision moves. A refused replacement or a refused store restores the board as it was. The revision a claim's
  answer gives the machine is the sequence number its `TaskChanged` is stored at. Test: `history_read_and_stale_failed_dispatch_are_guarded`.
- **History is the hub's and bounded (C6).** A machine's `TaskHistoryRecorded` is refused when it arrives and ignored when the history is
  rebuilt. Rows are stored with their change in one transaction and kept to 100 per task and 1024 per board
  (`history_keeps_only_the_recent_rows_per_task_and_board`). After a purge, an archived task's rows never show under a new task: task
  numbers only grow (`import_tasks` takes the larger one), the number is stored with the board, a merge starts above every number, and a
  person's new task skips every number still in use.
- **A failed dispatch gives back only its own claim (C7).** `task_dispatch_release` releases a claim only for the calling machine's own
  agent, in the board's folded project, at the exact revision. An agent cannot call it.

## Checked and intended

- Within a project the person holds, the people in the history stay visible: `actor_user_id` (who edited, took back, gave or decided)
  is never blanked, and a task's detail and dependencies reach every holder of the project. ADR-0148 point 5 opens a task's detail and
  history to members within scope, and a person's identity within a shared project is team information (agent-113's ruling). ADR-0049
  Amendment B point 2 hides only the owning agent, its context and its held paths from someone without the agent's machine.

## Test added with this audit

No test fed the claim revision from a real dispatch's claim answer into `task_dispatch_release`; the hub test read the number
from the view instead. `crates/agora/tests/hub_dial.rs`
`a_dispatch_whose_prompt_is_dropped_gives_the_shared_task_back_with_the_claims_own_revision` now runs it end to end through a real hub
and node. The owner gives a shared task to an agent that is in a turn. The turn is cancelled with its queue. The node gives the task back
with the revision from the claim's answer, and the hub opens the task again with a `DispatchFailed` row. The test was seen failing first
by mutation: with the revision numbered one higher in `board_call`, the hub refused the give-back and the task stayed claimed.

The evidence is in `.temp_files/ledger_shared-board-adr0049b-adr0148.md` on blackview.
