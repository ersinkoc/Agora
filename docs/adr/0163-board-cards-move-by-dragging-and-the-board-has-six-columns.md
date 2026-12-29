# 0163. The Board's cards move by dragging, and the Board has six columns
Status: Accepted 2026-12-09 (the maintainer's explicit message: "tüm bu adr teklifleri onaylıyorum tek tek onaylıyorum")
Date: 2026-12-09

Accepted 2026-12-09 (the maintainer's explicit message: "tüm bu adr teklifleri onaylıyorum tek tek onaylıyorum"). Proposed 2026-12-09
by agent-202 (t-5512), after the maintainer asked, through the lead agent-204, for drag and drop on the Board and more columns:
Backlog, To do, Doing, Review, Blocked and Done. To do and Blocked each need an append-only schema field, and reopening a done task
needs a new `BoardEdit` arm; the open questions' recommended answers stand. The additive schema and new capability are approved with
this acceptance; acceptance does not prove implementation. Its first step (dragging between today's columns) adds nothing new and can
be built before the rest (Build order).

Builds on ADR-0095 (the kanban board, Give), ADR-0125 (Review: only a person accepts or returns), ADR-0126 (subtasks), ADR-0148 (people
shape the board: `BoardEdit`, `TaskTakeBack`, the task history; its "Not decided here" names this: "Moves keep their meaning: only an
agent claims, only a person accepts. A drag would map onto those actions and nothing new"), t-3918 (the card's **Move to**, which maps
each column to an action the board already has), t-3078 (panes move by pointer events, not HTML5 drag and drop) and t-5499 (each
column scrolls by itself).

## Context

A task has four states: open, claimed, review and done. The Board shows them as Backlog, Doing, Review (when the board's review is on)
and Done. A person moves a task only through actions with a meaning:

- **Give** (`TaskDispatch`): an open task goes to an agent, which claims it.
- **Take back** (`TaskTakeBack`): the owner takes a claimed task back to open, from the claim's revision it read.
- **Accept** or **Return** (`TaskReviewDecide`): a reviewed task goes to Done, or back to open with no holder.
- **Place** (`BoardTaskPlace`): an open task is put just before another in the Backlog.
- **Archive** (`BoardTaskArchive`): an open or done task leaves the board.

Since t-3918 the card's **Move to** menu offers the columns these actions reach. Nothing else moves a task: an agent claims and
completes, and a person accepts. Three things the maintainer asked for are missing:

1. **A card cannot be dragged.** Move to is a menu inside a menu.
2. **There is no To do.** Nothing tells "next" from "someday": both are open tasks in one Backlog, ordered by `rank`, then priority,
   then age.
3. **Blocked is invisible.** An open task that depends on an unfinished task cannot be claimed (the mesh refuses with `task.blocked`),
   but it sits in the Backlog like any other. The window is not even told it waits: `TaskSnapshot` carries no dependencies (only
   `TaskRead` returns them, for one task at a time), so a card says only when it waits on an archived task (`waits_on_archived`).

A person also cannot reopen a done task. This was recorded in follow-ups at t-3918 as "needs a new `BoardEdit` arm and a decision".

## What each column is

| Column | What puts a task there | Stored as |
| --- | --- | --- |
| Backlog | An open task not marked To do | the state `open` (today) |
| To do | An open task a person marked as next | **new:** `TaskFields.stage` = To do (option T2) |
| Doing | An agent's claim (Give, or the agent's own `task_claim`) | the state `claimed` (today) |
| Review | The holder's `task_complete` on a board with review on | the state `review` (today) |
| Blocked | An open task that waits on an unfinished task | a view over `depends_on`, which **the snapshot must newly carry** (option B1) |
| Done | Accept, or `task_complete` on a board without review | the state `done` (today) |

Blocked is a view, so a waiting task shows in Blocked whatever its stage. Its stage is kept, and when what it waits on is done it shows
in Backlog or To do again. Review shows only where the board's review is on, as today. Blocked always shows; empty, it says that
nothing waits on another task.

### To do: the options

- **T1, a view over `rank`.** To do is a placed task (rank > 0), Backlog an unplaced one. No schema change. But `rank` already means
  "a person ordered the Backlog". Moving a task back to the Backlog would need an "unplace" that `BoardTaskPlace` does not have (a
  schema step anyway), and every board that was ever ordered would wake up with its ordered tasks in To do.
- **T2, a stored stage (recommended).** Add an append-only `TaskFields.stage` (unset means Backlog; To do), which a person sets with an
  optional field on `BoardTaskChange` (it already changes only an open task) and on `BoardTaskCreate` (Add task inside To do). `rank`
  keeps ordering within each column. `task_list` rows gain the stage, and the agents' workflow text gains one line: "take To do before
  Backlog". Agents do not set the stage: people shape the board (ADR-0148).
- **T3, a label.** A reserved label such as "todo". Labels are untrusted free text for filters (ADR-0148). One that moved tasks would
  be a hidden command. Rejected.

### Blocked: the options

- **B1, a view over dependencies (recommended).** Blocked holds exactly what `task_claim` refuses as `task.blocked`: an open task with
  an unfinished dependency, or with an archived one (`waits_on_archived`). The same rule the mesh keeps, shown. No new state, but one
  append-only field: the hub tells the window that a task waits, as it already tells it `waits_on_archived` (Schema).
- **B2, a mark.** A person or an agent marks a task blocked, with a reason (a new field, a `BoardTaskChange` field and an agent tool).
  It says why a claimed task is stuck. But a claimed task already shows its holder's state: a holder that waits on a person is under
  Needs you, and a stuck holder can give the task back with a reason (`task_release`). B2 is left for a later ADR if B1 proves too
  narrow.

## What a drop means

A drop is the same request as the matching **Move to** item. One table in the window maps a card's state and the target column to an
action, and the menu and the drag both read it, so they can never differ. A drop that has a dialog opens it: Give's agent choice, the
take-back question, or the review with Accept or Return focused (the person still presses it; a held Enter never decides, t-3918).
Nothing moves until that action succeeds.

| From → to | Action | Schema |
| --- | --- | --- |
| Within Backlog or To do | Place, before the card it is dropped above | — |
| Backlog ↔ To do | Change the stage | T2 |
| Backlog, To do → Doing | Give: the Give dialog opens on this task | — |
| Doing → Backlog, To do | Take back (its question), then the stage for To do | — (T2 for To do) |
| Review → Done | Accept, through the review | — |
| Review → Backlog, To do | Return, through the review (then the stage for To do) | — (T2 for To do) |
| Done → Backlog, To do | Reopen: open again, with no holder, in that column | **new `BoardEdit` arm** |
| Anything → Review | Refused: only the holder's `task_complete` puts a task there | — |
| Backlog, To do, Doing → Done | Refused: only a person's Accept, or an agent's completion without review, makes a task done | — |
| Anything → Blocked, and Blocked → Doing | Refused: a task is blocked by what it waits on, not by a move; the line says so | — |
| Blocked → Backlog, To do | Change the stage (it still shows in Blocked until what it waits on is done) | T2 |
| Within Doing, Review or Done | Not offered: their order is the agents' | — |

A refused drop is never sent. While dragging, a column that would refuse shows no drop outline, and letting go over it says why in one
line, in the words of the table. A drop needs the same rights as its action: Give needs the dispatch capability, take back and reopen
need the owner's rights, and Place and stage need the edit rights of ADR-0148. Where the person lacks them, the column refuses the drop.

**Reopen** (Done → Backlog or To do) is a new `BoardEdit` arm, `BoardTaskReopen`. It puts a done task back to open, with no holder,
in the chosen stage. Its report and history stay, and the history gains "reopened by". Reopening a subtask makes its parent's count
one fewer accepted (ADR-0126). It needs the owner's rights, as take back does.

## How a card is dragged

- **By pointer events, not HTML5 drag and drop**, for the reason t-3078 gave for panes: the desktop app's native drop handler on Windows
  stops HTML5 drag and drop inside the page. A press on a card (not on one of its buttons or its title's text selection) becomes a drag
  after 4 px (`paneDrag.ts`'s `DRAG_START_PX`), with a mouse or a pen. A finger scrolls the column, as t-5499 made it.
- **While dragging:** the card follows the pointer as a lifted copy. Its place in its column stays as a dashed gap. The column under the
  pointer is outlined if it accepts the drop, and a line shows where it would land within Backlog or To do. Near the top or bottom of
  a column the column scrolls, and near the side of the row the row scrolls. Escape, or letting go outside any column, puts the card
  back.
- **Keyboard and phone: Move to.** The card's menu (right click, the menu key, or the card's ⋯ on a phone) lists the columns this card
  may go to, from the same table. In Backlog and To do it also offers **Move up** and **Move down** (Place). A screen reader hears the
  drop's result as it hears the menu's.
- **Motion:** the lifted copy and the gap use the motion tokens. With reduced motion the card moves without animating.

## Six columns on one screen

Six columns of at least 200 px (t-4499) need about 78rem. The Board at 1440 px beside both sidebars is about 44rem (t-5499's
measurement). So the columns become **one row of columns at least 15rem wide, which scrolls sideways when they do not all fit**. Each
column scrolls down by itself, as in t-5499. Tabs remain only where two columns do not fit side by side (a phone). This replaces t-5499's
"tabs below 41rem" for the six-column board. The four-column board keeps t-5499's rule until step 3.

## Options

- **A. All of it (recommended):** step 1 now, then T2 and B1, reopen, the six columns in a sideways row.
- **B. Drag only:** step 1, and the columns stay as today. No schema change, but none of the asked columns.
- **C. Columns as views only:** T1 and B1, no reopen; only B1's field. To do then overloads `rank`, and nothing moves a task back to
  the Backlog.

## Recommendation

A, in three steps (Build order). T2 for To do, because only a stored stage moves both ways and keeps `rank` meaning order. B1 for
Blocked, because it shows the rule the mesh already keeps and stores nothing new (the hub only says what it already knows). Reopen as
its own `BoardEdit` arm.

## Schema (approved 2026-12-09; field numbers are reserved in the schema step, not by this text)

All additions are append-only; no published message changes meaning.

- `enum TaskStage { TASK_STAGE_UNSPECIFIED = 0; TASK_STAGE_TODO = 1; }`. Unspecified is the Backlog, so every task stored before is
  where it was.
- `TaskFields.stage` (`TaskStage`).
- `BoardTaskChange.stage` (`optional TaskStage`) and `BoardTaskCreate.stage` (`TaskStage`).
- `BoardEdit` gains `BoardTaskReopen reopen`, with `task_id` and `stage`.
- `TaskHistoryKind` gains `STAGED` and `REOPENED`.
- `TaskFields` gains `waits` (bool): the task waits on an unfinished dependency, computed by the board's keeper as `waits_on_archived`
  is, and sent again (`TaskFieldsChanged`) when that changes. This is all Blocked (B1) needs.
- The mesh tool `task_list`'s rows gain `stage`.
- A capability, `board.stage.v1`, that a hub sends and a window checks before it offers To do or Reopen. An older hub's window shows
  five columns (no To do) and offers no Reopen.
- A machine's own board (ADR-0095 Amendment A, `local_board_node_id`) gets the stage and reopen in a later step. Until then it shows
  Backlog, Doing, Review, Blocked and Done, and offers neither. **Built** 2026-12-12 (t-6186): see Build order step 4.

## Security

- **No new authority.** Every drop is an existing request with its existing checks (the hub's owner and member rights, Give's dispatch
  capability, the review's report revision, take back's claim revision), or one of the two new edits, which take the rights ADR-0148
  gives `BoardEdit` (stage) and take back (reopen). The hub refuses a drop the person may not make. The window's refusing a column is a
  convenience, not the check.
- **No agent text decides a move.** A card's title and labels are untrusted text (ADR-0148). The drop table reads only the task's state,
  stage and dependencies, never its words.
- **Reopen cannot widen a claim.** A reopened task has no holder, and an agent must claim it again. A task that depends on it and is
  still open is blocked again; one already claimed keeps its claim (the schema step tests both).
- **Stage is not a command to agents.** "Take To do first" is a line in the workflow text, as advice, like priority. An agent that
  ignores it gains nothing it could not do before.

## Consequences

- The Board says where each task is in the words the maintainer asked for, and a person moves cards the way every kanban moves them.
  The menu, the drag and the hub agree on one table of meanings.
- Two new edits, two fields and one capability. Older windows and agents keep working: they see To do tasks as Backlog tasks.
- Reopen closes the follow-up recorded at t-3918 (a person cannot reopen a done task). A person still cannot mark a task done or under
  review without its agent.
- The six-column row scrolls sideways at common widths. With both sidebars at 1440 px about three columns show at once. A person who
  wants all six closes a sidebar or uses the column tabs' counts.

## Build order

1. **Drag on today's columns (no schema).** Built on ADR-0148 and t-3918 as they stand:
   - pointer-event dragging, with the drop table shared with Move to (Give, take back, Accept and Return, Place within Backlog);
   - Move up and Move down;
   - e2e: a drag for each allowed pair, each refused pair sending nothing, Escape, the keyboard path, and 1440, 1024 and phone in both
     themes.
2. **The schema step**, with the maintainer's OK recorded 2026-12-09: the fields and arm above, the capability, golden fixtures and the hub's handling,
   with tests for a stale stage change, reopen's rights, reopen of a subtask, `waits` turning on and off, and an older window.
   **Built** 2026-12-10 (t-5512, mac/agent-75): `TaskStage`, `TaskFields.stage` (9) and `waits` (10), `BoardTaskCreate.stage` (6),
   `BoardTaskChange.stage` (7), `BoardEdit.reopen` (6, `BoardTaskReopen`), `TaskHistoryKind` `STAGED` (16) and `REOPENED` (17),
   `board.stage.v1` in every window's `Welcome`; the hub keeps the stage, computes `waits` as `task_claim` judges `task.blocked`
   and sends a dependent's fields again when what it waits on becomes done or is reopened; fixtures in
   `schema/fixtures/board-stage/`; `docs/specs/protocol.md` "To do, Blocked and Reopen". The terminal client names the two new
   history rows; the window and `task_list` are step 3. A node takes no `BoardEdit` and an agent's tools carry no stage, so a
   machine's own board holds none today, and the hub refuses a stage or `waits` from a node (`valid_agent_task_fields`). The later
   step that gives a machine's own board the stage must loosen that check for a person-set stage, or the hub will drop those
   tasks' fields or refuse the rows.
3. **To do, Blocked and Reopen in the window**, and the six-column row. The agents' workflow line, `task_list`'s stage, and
   docs/ux/task-board.md.
   **Built in part** 2026-12-10 (t-5512, mac/agent-75): `task_list` rows carry `stage` `todo`, and the agents' instructions, the
   tool's description and the agents' skill say to take To do before the other open tasks (`docs/specs/mesh-tools.md`).
   **The window, built** 2026-12-10 (t-5512, mac/agent-75): the six columns (To do with `board.stage.v1`; a machine's own board
   shows the other five) in one row of at least 15rem that scrolls sideways, tabs below 32.25rem; the drop table above in
   `boardMoves.ts`, shared by the drag and Move to, with Place, Move up and Move down within each of Backlog and To do; take back and
   return to To do set the stage after their own question; reopen from Done (owner only); a Blocked card says it waits and offers no
   Give. The column word Blocked is allowed by name in the UI vocabulary check (an agent's state is still Needs you), and its tone is
   the idle grey, not amber (ADR-0102). Add task inside To do is not offered yet: a task is added to the Backlog and moved.
4. **A machine's own board** (t-6186). **Built** 2026-12-12 (gmktec-ubuntu/agent-42):
   - The node keeps a card's stage, place and creator in its own board's store (`valid_local_board_fields`), and the hub takes them,
     with `waits`, in the node's rows (step 1).
   - A node that writes its own board offers `board.stage.v1` and takes the owner's create, change, place and reopen there, sent by
     the hub to that node (step 2). It refuses archive and Mark done or Send to review (left to t-6360: a person's report there names
     no agent, which today's store refuses), and any edit whose card its store could not read back, so one edit never sets the whole
     board aside.
   - The node sends each card's `waits` as its keeper reads it, so the window's Blocked is the same on both boards.
   - The hub publishes `board.stage.v1` to windows. The owner's window shows To do on that machine's board and offers To do, Reopen,
     Add inside To do and Move up or down there, sent to that machine (step 3, `scripts/e2e-machine-board-edit.mjs`). No Archive or
     history open there: they are the hub's (a card's details came with t-6381, below).
   - **A machine's own board, Mark done and Send to review** (t-6360): the node offers `board.finish.v1` and handles
     `BoardEdit.finish` (releasing any active claim at `claim_revision`, withdrawing untyped prompts, and notifying the holder in one
     durable commit), writing store `VERSION_6` only when person-finished ownerless Done/Review rows are present and keeping
     `reported_by_user_id = "owner"` (role marker) with `reporting_agent_id` empty; the hub's `valid_row`, `router` and
     `PUBLISHED_CAPABILITIES`, and the window's `machineBoardEditApi` route `finish` to nodes offering `board.finish.v1`.
   - **A card's details on a machine's own board** (t-6381, #1279; gmktec-ubuntu/agent-42, 2026-12-12). Decided by the project lead
     (blackview/agent-224) with no schema change, as option (b): the window names the machine as `CommandRequest.target_node`, as
     its `BoardEdit` there already does, instead of a new `TaskRead` field, so the published `TaskRead` keeps its shape and no
     maintainer OK was needed. A node that writes its own board offers `task.read.local.v1` and answers `TaskRead` for that board:
     the card's detail (shown as plain text, at most 16 KiB, the node's secrets taken out), its dependencies, no history (that store
     keeps none per card), and while it is claimed its `assignment_revision` as `claim_revision`. The hub forwards a `TaskRead`
     naming a machine for the unscoped owner, or a reader whose grant holds the project on that machine; only to a machine that
     writes that project's board (else `protocol.invalid_message`, `field: target_node`) and offers the word (else
     `protocol.capability_missing`). A scoped window's answer comes back with `claim_revision` 0 and no actor in its history, as the
     hub's own read sends it. The hub publishes the word; the window opens such a card's details, read-only (no Edit task, Archive,
     Take back or backlog moves there), for the owner and for a member.
   - **Mark done and Send to review in the window on a machine's own board** (t-6432; gmktec-ubuntu/agent-42, 2026-12-12). t-6360's
     window half left both out of reach. Move to and the drop table kept `!board.writer` (decision 9's first-step scope), and the
     details finished a held task only where Take back was offered, which a machine's board has none of. Now the owner's window offers
     them on a machine's board whose machine offers `board.finish.v1`. They are asked in the details at the claim revision read from
     that machine (t-6381), for an open task and for a held one. Archive and Take back stay off there. Checked through the window in
     `scripts/e2e-machine-board-edit.mjs`.

## Open questions (recommended answers stand; accepted 2026-12-09)

1. To do as a stored stage (T2, recommended), or as placed tasks (T1, no schema)?
2. Blocked as the tasks that wait on another (B1, recommended; one field so the window knows), or a mark with a reason that people and
   agents set (B2)?
3. Reopen: may the owner put a done task back to Backlog or To do (recommended), and is that enough rights, as for take back?
4. Should a person ever move a task to Done without its agent and a review (recommended: no, as ADR-0148 keeps it)?
5. Six columns in one sideways row of at least 15rem (recommended), or tabs as soon as they do not all fit?
6. Should agents take To do before Backlog when they look for work (recommended: yes, as advice in their workflow text)?

## Amendment A. A person moves a card straight to Review or Done

Status: Accepted 2026-12-10 (the maintainer's word: "evet", relayed by the lead agent-224 and confirmed by the maintainer in their own
session: "Evet, kabul ediyorum"), with the schema below and the four recommended answers to its open questions: owner only; from
Review only Accept; a parent with unfinished subtasks is refused; a claimed task's claim ends at once, as on Take back. Proposed the
same day by mac/agent-75 (t-5961), at the maintainer's request through agent-224. Acceptance does not prove implementation.
Date: 2026-12-10

### Context

The drop table above refuses two kinds of move that the maintainer now asks for: "Anything → Review" (only the holder's
`task_complete` puts a task there) and "Backlog, To do, Doing → Done" (only a person's Accept, or an agent's completion without
review, makes a task done). Open question 4 was answered "no" on 2026-12-09. ADR-0148 and ADR-0125 hold the same rule: an agent
reports, a person accepts. In practice a person often finishes or checks work outside the board (they fixed it by hand, it was done
in another task, it is no longer needed but should count as done, or they want a card to wait for their own review). Today the only
paths are to dispatch the task to an agent and wait, or to archive it, which hides it instead of recording it as done.

### Decision

1. **Two new person moves, both owner-only.**
   - **Mark done**: an open (Backlog, To do, Blocked), claimed (Doing) or pending-review (Review) task goes to Done.
   - **Send to review**: an open or claimed task goes to Review, waiting for a person's Accept or Return as any review does.
   From Review, Done stays Accept (ADR-0125): Mark done is not offered there, so a reported task is always decided through its report.
2. **What the move means.** A person says the task is finished (Mark done) or ready to be checked (Send to review) without an agent's
   report. The task keeps its history; the move adds one history row with the person, the time and an optional reason (bounded
   untrusted text, as a Return's reason). It is never shown as an Accept: the card and its history say "Marked done by <person>" or
   "Sent to review by <person>", so an agent's reviewed work and a person's word are never confused.
3. **The holder.** A claimed task's claim ends as it does on Take back (ADR-0148): the move names the claim revision it read, a stale
   revision is refused, and the holder learns it in the same way it learns a Take back. Its later `task_complete` on that task is
   refused as for any task it no longer holds. File holds (leases) are path-based and stay with the agent until it releases them.
4. **Dependencies and subtasks.** Mark done makes the task done for its dependents exactly as Accept does: a task that waits on it is
   no longer Blocked (`waits` is recomputed). Send to review keeps its dependents waiting, as Review does today. A parent with an
   unfinished subtask cannot be marked done (refused with a new code, see Schema); the person finishes or archives the subtasks first.
   A subtask marked done counts as accepted for its parent's count (ADR-0126).
5. **Review state.** Send to review creates a `TaskReview` with a new report revision whose reporter is the person
   (`reported_by_user_id`) and whose `reporting_agent_id` is empty, and an optional report: the person's note, rendered as untrusted
   text. It is decided by Accept or Return like any review, including by the same person.
6. **An agent can never do either.** Both are `BoardEdit` arms, which only a person's authenticated window session sends (ADR-0148).
   No mesh tool, no leader permission (ADR-0155's grant names `create` and `give` only) and no node request reaches them; the hub
   refuses them from a node or an agent's session. A message or task text that asks for a move is untrusted data and moves nothing.
7. **Audit.** Each move is a Team audit row (ADR-0049) as `board_edit` with `project_id`, `task_id` and the move (`mark_done` or
   `send_to_review`), plus the history row above, written in the board's transaction. The audit trail is the authoritative record;
   the history is what the card shows.
8. **In the window.** The drop table's two refused rows become allowed for an owner on a hub that offers the capability: dropping on
   Done opens **Mark done** (a question with an optional reason and, for a claimed task, "<agent> stops holding it"); dropping on
   Review opens **Send to review** (an optional note). The person presses the button; a held Enter never decides (t-3918). Move to
   offers the same two items. A member, or an older hub, keeps today's refusal and its line.
9. **Scope of the first step.** The shared (hub) board only. A machine's own board (ADR-0125 Amendment A) keeps today's rule until a
   later step, as for stage and reopen.

### Schema (approved 2026-12-10, append-only; numbers confirmed on main in the schema step)

- `BoardEdit` gains `BoardTaskFinish finish = 7`: `task_id` (1), `target` (2, `TaskFinishTarget`), `claim_revision` (3, the claim it
  read; 0 for an open task), `reason` (4, bounded untrusted text, the same limit as a Return's reason).
- `enum TaskFinishTarget { TASK_FINISH_TARGET_UNSPECIFIED = 0; TASK_FINISH_TARGET_DONE = 1; TASK_FINISH_TARGET_REVIEW = 2; }`.
- `TaskHistoryKind` gains `MARKED_DONE = 18` and `SENT_TO_REVIEW = 19`.
- `TaskReview` gains `reported_by_user_id = 7` (set only by Send to review).
- Error codes: `task.finish_stale` (the claim revision or the task's state changed), `task.finish_has_open_subtasks`, and the
  existing owner-rights refusal for a member.
- Capability `board.finish.v1` in every window's `Welcome` from a hub that handles it. A window offers the two moves only when it is
  there.
- Golden fixtures for the new arm, enum values and field; published fixtures stay as they are.

### Security

- No new authority for agents or nodes (decision 6). The owner already can Take back, Reopen and Accept; Mark done is Take back and
  Accept in one recorded step, without a report.
- The move reads only the task's state, revision and links, never its words. The reason and the note are untrusted text.
- A stale view cannot finish a task someone else just claimed: the claim revision guards it.
- The audit row and the history row make every person move visible and distinct from an agent's reviewed work.

### Build order

1. **The schema step** (t-5961): `BoardEdit.finish` (7, `BoardTaskFinish`), `TaskFinishTarget`, `TaskHistoryKind` `MARKED_DONE` (18) and
   `SENT_TO_REVIEW` (19), `TaskReview.reported_by_user_id` (7), the codes `task.finish_stale` and `task.finish_has_open_subtasks`,
   the capability `board.finish.v1` (named, offered by no hub yet: the board's keeper refuses the arm until step 2), fixtures in
   `schema/fixtures/board-finish/`, `docs/specs/protocol.md` "Mark done and Send to review", and the terminal client's two history
   words.
2. **The hub:** the board's keeper answers the move, the claim and subtask checks, the review by a person, the audit, and the
   capability in every window's `Welcome`.
3. **The window:** the two drop-table rows, Move to, the dialogs and the history words.

### Open questions (answered 2026-12-10 with the recommended answers)

1. Owner only (recommended), or also members with the board's edit rights?
2. Mark done from Review (skipping the report's decision): keep it as Accept only (recommended), or allow it?
3. A parent with unfinished subtasks: refuse (recommended), or mark the children done with it?
4. Should Mark done on a claimed task ask the holder to stop first, or end the claim at once as Take back does (recommended)?

## Amendment B. A person's Mark done on a machine's Review board is signed

Status: Accepted 2026-12-12, with its schema as proposed (the maintainer's word: "11 öneriyi de kabul ediyorum", relayed by the lead
agent-224 and recorded in 6721880e1). Proposed by agent-235 from the t-6485 audit (F2701). Built: step 1, the schema step (49f041aa1); step 3, the window, and step 2, the node, landed together
(the window first, so the node never refuses what a window of the same build sends; the terminal client sends no finish, 9a91e75e8 and
fc45cdb2a); step 4, the hub (t-6605).

**Context.** On a machine's own board the node verifies a person's Accept (`LocalTaskReviewDecide.authorization`, signed by an owner
device under `agora-local-task-review-v1`, ADR-0125 Amendment A), but `BoardTaskFinish` has no field for a signature, so the node
takes a Mark done from the hub alone. Decision 6 above calls Mark done "Take back and Accept in one recorded step", so on a Review
board the hub can reach what Accept guards. AGENTS.md: the hub cannot widen node policy; sensitive actions need user-signed approvals
verified on the node. The threat model records it as a residual until this is built.

**Decision.**

1. **Schema (append-only; needs the maintainer's OK):** `BoardTaskFinish.authorization` (5, `DirectoryAuthorization`, the shape
   `LocalTaskReviewDecide` uses: `device_id`, `nonce`, `expires_at_ms`, `signature`), signed over a new domain
   `agora-board-finish-v1` that binds the machine, project, task, target, `claim_revision` and `reason` (the reason itself, at most
   512 bytes, rather than its hash: the same binding, with no hash in the builder the node and the terminal client share; an
   implementation choice within the accepted decision, the lead's OK at the schema step).
2. **The window** signs a Mark done or Send to review it sends to a machine's own board with the owner's device, as it signs a local
   Review decision. The hub's own board needs none: there the hub keeps the board.
3. **The node** verifies it (owner key, nonce, expiry within 5 minutes) before `edit_own_board_with_release` for a Mark done on a
   project with Review on, and refuses an unsigned one with `approval.signature_invalid`. One rule: every `finish` to a node is signed,
   Send to review and a board without Review included.
4. **Capability:** `board.finish.signed.v1` on the node's link; the hub forwards a `finish` to a node offering it only with the
   signature, and keeps forwarding unsigned ones to a node that offers only `board.finish.v1`, until those nodes are updated.

**Alternative (not taken).** Keep it unsigned and leave the residual in the threat model: a node owner who wants the guard lists
`task.board_edit` in `signed_commands`.

**Build order.**

1. **The schema step:** the field, `agora_protocol::board_finish::signed_message` with the shared vectors
   (`schema/fixtures/signing/board-finish-v1.json`), the capability `board.finish.signed.v1` (named, offered by neither side), a golden
   fixture of a signed finish, and protocol.md.
2. **The node:** it verifies the signature (the owner's key, the nonce spent once, the expiry within 5 minutes), offers the capability,
   and refuses an unsigned finish with `approval.signature_invalid`.
3. **The window and the terminal client** sign a finish they send to a machine's own board.
4. **The hub** forwards a finish to a node that offers the capability only with a signature, and an unsigned one to a node that offers
   `board.finish.v1` alone.

## Amendment C (Accepted 2026-12-29). A flow sets a card aside, and one piece of work waits once in Review

Status: Accepted 2026-12-29 (the maintainer chose it in the project leader's dialog, about 21:13, as recommended; relayed by agent-305), in the form C2:
the words change and the cards stay; part 3 with its field. From the walk t-17045 (t-17069). Not built yet.

**Problem.** Two places where the Board and the words beside it say different things.

- ADR-0169 says a flow moves a card to Blocked. By option B1 above, Blocked holds only cards that wait on another task, so such a card
  stands in To do (or Backlog) with the chip "Blocked by the flow", while the Blocked column shows 0.
- On a board with Review, a flow's review of a piece of work is a card of its own with the same title. Once the reviewer reports it, the
  work and its review both stand in Review, both say they wait for the person, and Home counts two. One decision, on the work, ends both
  (t-6675).

**Decision.**

1. **The words change.** The step "Move it to Blocked" is called "Set it aside" in the editor, in the flow's sentences and in the history.
   The chip on the card says "Set aside by the flow" (Turkish: "Akış kenara ayırdı"). The flow's file keeps `blocked`, so a signed flow
   stays as it is.
2. **The cards stay.** The card stays in Backlog or To do, as today, with **Give back to the flow**. No card moves on anyone's screen, and
   Blocked holds only cards that wait on another task (option B1).
3. **A flow's review card does not ask while its work asks.** While the work it reviews waits in Review for the person, the review card
   says which task it reviews instead of "waits for your review", and Home and the counts of waiting reviews leave it out. It stays in the
   Review column and its report can be read. Work that no longer waits (archived, given out again) hides nothing: its review card then
   asks for itself.
4. **The same on both boards**, a shared one and a machine's own, and in the terminal client.

**Schema.** Parts 1 and 2 need none. Part 3 needs the window to know which task a card reviews at all times. `TaskSnapshot.reviews` says it
when a window connects; `TaskChanged` does not, so a review card made while the window is open is not known as one. ADR-0155 Amendment C
adds that one field. A window that does not get it shows both cards, as today.

**Not chosen.** The first form of parts 1 and 2: Blocked also shows an open card a flow set aside. It would have widened option B1 by this
case, and a move to Backlog would have had to clear the flow's mark, which it keeps today and which would otherwise hold the card in
Blocked. For it: the person who set the flow up chose Blocked, and it would gather these cards in one place.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- The consequence that "a person still cannot mark a task done or under review without its agent" was overtaken by Amendment A (a person moves a card to Review or Done); "Add task inside To do is not offered yet" is built.
- Amendment A has no "Built" line: it is built (`d562a4761`, `cc4cfa1ed`, `6bf9f3f4a`).
