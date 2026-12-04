# 0148. People shape the board, and an agent can give a task back
Status: Accepted (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K2)
Date: 2026-12-02
Proposed by agent-113 after the maintainer asked for it (2026-12-02): "kanbanların çok daha iyi olması gerek, şu anki sistem çok basit
duruyor; hem webui'da görüntü hem de içerik ve işleyiş olarak daha profesyonel kanban; kanban dispatch işinin agentlara iyi anlatılması;
çoklu ajan, makine vs de olsa tertemiz bir sistem istiyorum". It adds window commands and task fields (schema) and a new agent tool, so it
waits for the maintainer's decision.

Builds on ADR-0095 (the board and dispatch), ADR-0125 (Review), ADR-0126 (subtasks), ADR-0109 and ADR-0121 (handoffs), ADR-0131 (take the
next task). It changes no published message; every part is a new command, field or tool.

## Context

The board is one store per project. A project on two or more machines keeps its board on the hub; otherwise the node's broker keeps it.
Today:
- **Only agents create tasks.** A person cannot add, edit, order or remove a task from the window. The one exception is a GitHub
  investigation. The window can only give an open task to an agent, and accept or return a reviewed one.
- **A task has a title, a detail, dependencies and an owner, and nothing else.** On this project's own board, owners were written into
  titles by hand (`[agent-164] …`), and nothing said which task matters most.
- **A claim cannot be given back.** The board has no release (`docs/specs/mesh-tools.md`: "the board has no release"). An agent that
  cannot finish, stops, or waits on a person keeps its task until someone hands it on. On 2026-12-02, open tasks waited for hours,
  claims sat with idle or blocked agents, and a reassignment (agent-164 to agent-169) was done by hand.
- **A card shows only the present.** Who created a task, who claimed it, handoffs, reports and review decisions all reach the window as
  events, but no card or panel puts them in order.

## Proposal

1. **People create and edit tasks from the window.** The new command `BoardEdit` (owner, and members within their project scope; never
   viewers) can:
   - create a task (title, detail, depends_on, priority, labels);
   - edit an open task's title, detail, priority and labels;
   - set its place in the Backlog (a rank);
   - archive a task that is open or done.
   A claimed task's text is not changed under its agent. The hub, or the node for a node-local board, applies it as the agent's
   `task_create` is applied today, with the same size limits and the same untrusted-text handling. Tasks a person creates carry
   `created_by` (the person, never an agent), shown on the card.

2. **Two fields: priority and labels.**
   - `priority`: none, low, normal, high or urgent. It sorts the Backlog after the rank, and an agent's `task_list` and `task_take_next`
     (ADR-0131) prefer higher priority.
   - `labels`: at most 8 short words, for the window's filters.
   Both are additive fields on the task as `task_list` and the snapshot carry it. `task_create` takes them as optional arguments, and an
   agent's own values are kept as its words.

3. **An agent can give a task back.** A new tool, `task_release {task_id, reason}`, releases a task the caller holds: the task returns to
   open, and the reason is kept on the task and shown on its card. A dispatch that never reached its agent releases its task the same way
   (today a shared task then stays claimed).

4. **A person can take a claim back or move it.**
   - On a claimed task, **Take back** returns it to open with "taken back by <person>".
   - **Give to another agent** dispatches it to another agent of the project. That agent receives the previous holder's last handoff
     summary or release reason with the prompt, outside the untrusted fence and marked as earlier notes.
   - The card marks a claim whose agent has ended, has needed you for more than 30 minutes, or has been idle for more than 30 minutes
     with the task claimed and no lease, as **stale**, so these actions are offered where they matter.

5. **A task's detail can be read from the window.** The snapshot carries only a task's title. The detail, the text that says what done
   means, never reaches the window, so a card cannot show it. A new command, `TaskRead {project_id, task_id}`, returns the detail
   (bounded, untrusted text shown as plain text) and the task's history (point 6). It is open to the owner and to members within
   scope.

6. **Each task keeps its history.** The hub, or the node, keeps a bounded log per task: created, edited, claimed, dispatched, handed off,
   released, completed (with the report), accepted or returned, and archived. Each entry has who did it and when; the text is the
   existing report or reason. The window's task panel shows it. The log is capped per task (the newest 100 entries) and per board,
   and an export carries it (ADR-0086).

7. **Agents see the same board.** `task_list` rows gain priority, labels, created_by and the release reason. `workspace_status` names the
   caller's own claimed tasks first. The workflow text the agents read (283dc23f6) gains one line: "give back with `task_release` what
   you cannot finish".

## Not decided here

- Drag-and-drop between columns. Moves keep their meaning: only an agent claims, only a person accepts. A drag would map onto those
  actions and nothing new.
- Due dates, estimates and assigning to a person.
- A WIP limit per column.

## Open questions for the maintainer

1. Members create and edit tasks within their project scope (proposed), or the owner only?
2. Stale after 30 minutes (proposed): right?
3. Priority levels: none, low, normal, high, urgent (proposed), or fewer?

## Build order (when accepted)

1. Schema step: `BoardEdit`, `TaskRead`, the task fields, `task_release`, and the task log events, with new fixtures only.
2. Hub and node: apply, scope, limits, the log, and release on a failed dispatch.
3. Agents: the tool, the `task_list` fields and the guidance line.
4. Window: create and edit, the task panel with its detail and history, take back and move, the stale mark, filters by label and priority, and the
   new card design (which needs none of this and is built before it).
5. Terminal client: create, take back, and the panel's history.

Each step is reviewed before main, with tests and screenshots in both themes.

## Wire slice

The command is additive. `CommandRequest.board_edit` (179) addresses a project's shared board and carries one create, change, place,
or archive operation. `CommandOk.board_edit` (79) carries the resulting task ID. A change to a task's metadata uses
`Event.task_fields_changed` (119), and a snapshot can carry the same metadata in `TaskSnapshot.fields` (12).
An absent fields message preserves existing task behavior. The active hub accepts this command with `board.edit.v1` from an
unscoped owner. A node cannot publish a shared-board metadata event. The authority slice limits new active cards to 1,000 and
keeps up to 5,000 archived cards. It preserves rows referenced from other retained cards and indicates an archived unfinished
dependency on the active card. The node relays an agent's give-back to a supporting shared board after redacting known secrets
in the reason.

## Shared history and claim control

`TaskRead` takes command tag 182 and result tag 81. `TaskTakeBack` takes command tag 183. `TaskHistoryRecorded`
takes event tag 122. The reassignment revision is `TaskDispatch.replace_claim_revision` (7). Tag 6 is left for
`local_board_node_id` as designed in ADR-0095 Amendment A.

## Agent tools and local Review

Agents can set priority and labels at creation. Open-task lists and automatic pickup honor explicit rank and descending priority.
An old task-ID cursor continues in the original numeric order. Workspace status puts the caller's claimed tasks before
other unfinished work. A node-local Review board commits agent give-back and its reason together.
`LocalTaskBoardRow.fields` (8), `BoardJoinTask.fields` (6), and `BoardJoinTaskV2.fields` (14) preserve permitted
metadata during publication and board transfer. The hub qualifies a transferred release actor with the authenticated source node.
