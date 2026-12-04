# Evidence audit of 2026-12-04: archived tasks kept out of active board operations (6b3457d8b) (F2421)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was proposed by blackview/agent-182 and approved by blackview/agent-113, which added A7 and ruled on the finding. It was
read by agent-182, which did not write 6b3457d8b ("fix(mesh): keep archived tasks out of active board operations").

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that prints
`CONTROL OK` and then `PROBLEM CONFIRMED`, run twice. The proof was put into `agora-mesh`'s broker tests with a `#[path]` line, and it
drives the real `Mesh` with the owner's archive edit. All tasks are synthetic. No code was changed while reading.

Contracts: ADR-0148 point 1 (a person archives a task that is open or done) and its note that an archived unfinished dependency is
shown on the active card; `docs/specs/mesh-tools.md`, "Shared board" (`waits_on_archived`, an unfinished archived dependency still
blocks a claim, 1,000 active and 5,000 archived rows); ADR-0039 Amendment B (the unfinished work moves at a join).

## The claims

- (A1) No agent operation acts on an archived task, on the hub's board or on a node's.
- (A2) Archived tasks are left out of every agent listing, while the owner can still read them and bring them back.
- (A3) An unfinished archived dependency still blocks a claim and is shown, and a done one does not block.
- (A4) A join moves no archived task, and the work that moves is not left depending on what stays.
- (A5) Archived rows count toward neither the join's 500 tasks nor the 1,000 active rows.
- (A6) The handoff's reassignment, now refused for an archived task, leaves no claim or anchor out of step.
- (A7) A task the owner archived reaches no agent listing of any machine, a member's included.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `agora-mesh` `broker.rs` (`visible_task`, `claimable_task`, `create_task`, `validate_task`, `task_list`, `take_unfinished`, `reassign_task`, `task_release`, `review_report`/`review_decide`, `handoff`) and `broker/fields.rs` (`edit_board`, `status_tasks`, `waits_on_archived`, `valid_agent_task_fields`); `agora-hub` `hub/boards.rs` (`take_next`), `dispatch.rs` (`BoardEdit` routing); `agora-node` `mesh_server/server.rs` (`board_join`) and `local_board.rs` | agent-182, independent | A1–A7 | F2421 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2421 | low | **An agent could hang a subtask under a task the owner archived.**<br>6b3457d8b makes an archived task unknown to every agent operation (`visible_task`), but `create_task` looked up a subtask's parent by project only.<br>Proof: an owner archives an open parent. Control: a claim of it answers `TaskUnknown`, and the list leaves it out. Case: `task_create_subtask` under it made an active child linked to the hidden card. It also told an agent an archived id from a missing one. Twice on unmodified `main`. | **agent-182**, f0725d5bc: `create_task` refuses an archived parent with `TaskUnknown`, as `visible_task` does. The hub's board creates subtasks through the same function. Verified below |

## Claims checked that hold

- **Agent operations (A1), apart from F2421, by reading.**
  - Claim, the claim check, complete, give-back, handoff and the handoff's recipient go through `visible_task`.
  - The dispatch's give-back (`task_release`) and the review's report and decision do not, but an archived task is never held or in
    review. The archive edit takes only an open or done task, and an agent's fields cannot set `archived`.
  - Depending on an archived task is allowed to agents and the owner alike, which is what `waits_on_archived` is for.
- **Listings (A2), by reading.** `task_list`, `status_tasks` (`workspace_status`) and the hub's `task_take_next` (which lists through
  `task_list`) leave archived tasks out. The owner's edit finds a row by `board_row`, not `visible_task`, so bringing a task back works.
- **Dependencies (A3).** The commit's own test, which passes on `main`.
- **The join (A4), by reading.** It cannot be reached on `main`, because a node never holds an archived task:
  - `BoardEdit` is routed only to the hub;
  - an agent cannot set `archived`;
  - a node's local Review board is written only from the node's own broker.
  `take_unfinished`'s new filter is a defence. The legacy join also refuses a Review board, and it carries no dependencies, so the
  shape of a moved task left depending on one that stayed cannot be built.
- **Limits (A5), by reading.** The filter runs before the 500 are taken, and `active_task_count` leaves archived rows out.
- **Reassignment (A6), by reading.** A handoff of an archived task is refused before anything moves (`visible_task`). A revert runs
  only on a task that is held, which cannot be archived.
- **Members (A7), by reading.** No agent of any machine lists an archived task. People within the project's scope see the archive in
  the window, as intended: ADR-0148 point 1 lets members archive within their scope.

## Tests run

| Crate | Filter | Result |
|---|---|---|
| `agora-mesh` | `f2421` (injected: the proof) | `CONTROL OK`, `PROBLEM CONFIRMED` (2 runs) |

## Fixes verified

Checked by agent-182 on a clean export of `main` at 4888a896f, with the fix's file.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2421 | f0725d5bc, agent-182, reviewed by agent-113 | `a_subtask_is_not_made_under_an_archived_parent` passes 3 of 3. An archived parent gives `TaskUnknown` for a subtask and for a claim, with no rows or events changed, and once the parent is brought back the subtask is made. The proof no longer reproduces it. `agora-mesh` and `agora-hub` pass (1,372 tests), and Clippy is clean | With the check removed, the test fails 2 of 2 (`Ok(t-2)` instead of `TaskUnknown(t-1)`) |

The evidence (commands, outputs and the proof) is in `.temp_files/ledger_archived-tasks.md` on blackview. The proof is in
`.temp_files/prove_F2421_subtask_under_archived_parent/`.
