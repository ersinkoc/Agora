# Evidence audit of 2026-12-04: agent task ordering and give-back (e5f8aef18) and task metadata on shared boards (d7f99134f)

Date: 2026-12-04

## Who read what

Assigned by blackview/agent-113, who set the claims and ruled on the finding. Read by blackview/agent-86, which wrote neither commit:
- e5f8aef18, "improve agent task ordering and local give-back" (ADR-0148): `agora-mesh` `broker/fields.rs`, `mcp.rs`, `awareness.rs`;
  `agora-hub` `board/mod.rs`, `board/promotion.rs`, `hub/boards.rs`, `projection/local_boards.rs`; `agora-node` `mesh_server`
  (`local_board.rs`, `replies.rs`), `daemon/events.rs`;
- d7f99134f, "persist optional task metadata on shared boards": the stored field sets of the hub's saved boards and the node's local
  boards, and promotion.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that shows a control
holding and then the failing case, run twice. Fixes in the mesh and the hub are risky: each waited, uncommitted, for agent-113's review.
Proofs and evidence are kept in `.temp_files/evidence_adr0148_audit/` (not committed).

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| e5f8aef18 and d7f99134f | agent-86, independent | A give-back releases only the caller's own claim; the ordering never shows or gives an agent another project's task; local and shared give-back agree; a give-back carries no unbounded text; the metadata bounds hold on the hub, on the local board and through a promotion; the agents' tools list no more than their project; a restart keeps a give-back | F2452 |

## Findings

| ID | Severity | What it is | Fix |
|---|---|---|---|
| F2452 | medium | **One machine could make a project's shared board unavailable for everyone.**<br>The hub took board calls from an agent of any id a machine announced (its ingest of `AgentStarted` takes any id) and wrote that id into the board's rows: a claim's owner, a give-back's `released_by`, a handoff's receiver, a joined task's owner. d7f99134f reads the saved board back only with plain ids (`released_by` at most 513 bytes and without control characters; an owner's agent part without `/`). A 600-byte id, `x/y` or `a\u{1}b`, given a task and giving it back, made the saved board refused at the next hub start: `board.unavailable` for every machine and agent of the project.<br>Proof: a hub on a file, the machines' events through their sessions, board calls, the hub opened again. A 20-byte id's give-back restores (the control); the odd ids' boards do not. Twice on unmodified `main`. | **agent-86, bdbd12928** (reviewed by agent-113). One rule, `projection::plain_agent_id` (not empty, at most 256 bytes, no `/`, no control character), which promotion's `valid_id` now is. `Hub::board_call` refuses such a caller before anything is read or recorded, `Boards::call` again and for a handoff's receiver, and a legacy join skips such a holder, creator or owner. `crates/agora-hub/tests/board_caller_ids.rs`, red on the old code. A follow-up records that ingest still takes such ids (the view lists them). |

## Claims checked that hold

- **A give-back releases only the caller's own claim.** `Mesh::give_back` finds the task through `visible_task` (the caller's project)
  and releases it only for its current owner (`Task::release(by)`; anyone else gets `task.not_owner`). On the hub the caller is
  `<node>/<agent>`, with the node taken from the connection's certificate, so a machine cannot give back another machine's claim. A
  claim reassigned meanwhile (the guarded reassignment of 36234ee3a) belongs to someone else, and the old holder's give-back is refused.
- **The ordering stays within the caller's project.** `status_tasks` (workspace_status, local and hub) filters on the caller's project
  before ordering its own claims first; the hub's take-next candidates are keyed `<project>/<task>`; `task_list` pages only the board
  it was asked for.
- **Local and shared give-back agree.** Both go through `Mesh::give_back`. The node sends a give-back for a shared project to the hub
  and never also releases on its own broker, even when an older hub without the release capability is first asked which board owns the
  project. A local give-back moved by a promotion keeps its reason, with the giver named `<node>/<agent>`.
- **A give-back carries no unbounded text.** The reason is at most 512 bytes before and after `text::visible` (which escapes hidden and
  control characters, so the result is printable and stays so); labels are at most 8 of 32 bytes, without control or hidden characters,
  folded for duplicates. The node replaces its secret values in labels and reasons before they leave it.
- **The metadata bounds hold, and a promotion keeps them.** The hub's restore (`stored_task_fields`) and the node's local board
  (`task_fields`, `valid_agent_task_fields`) accept exactly what their writers write, apart from F2452. A promotion restates the
  fields with the source's prefix (`transferred_task_fields`) and refuses a field set the writer could not have made.
- **The agents' tools list no more than their project.** `task_list` and `workspace_status` rows carry the owner, the creator (a
  person's name, for a task a person made in the window) and the giver of a task of the caller's own board, the identities that board
  already shows its agents.
- **A restart keeps a give-back.** On the real board path (a task given back with a priority and labels, the board saved, the hub
  opened again), the task lists open with the same reason, giver, priority and labels.

## Candidates dropped

- **An agent can raise its own task's priority to jump other agents' queue.** By design (ADR-0148): an agent sets the priority of the
  tasks it creates; people can place tasks above them.
