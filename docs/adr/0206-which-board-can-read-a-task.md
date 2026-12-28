# 0206. Tell the window which board can read a task
Status: Proposed
Date: 2026-12-22
Task: t-13517, F518815–F518819
Revised: 2026-12-28 (t-16645): option C alone is proposed; A is kept below as the alternative.

## The proposal in short (2026-12-28)

**Let the machine that wrote a card read it.** When the hub is asked for the details of a card that it lists but does not hold, it passes
the question to the machine whose agents keep the card, and shows that machine's answer. No message changes and no tag is used; a machine
says that it can answer with one new capability name. The question for the maintainer: **may the window read, and only read, a task's
description from the machine that keeps it?**

**Who meets it.** Every project that is on one machine, however many machines the hub has. Measured on 2026-12-28 with fake agents: a hub
with two machines online, the second one with another project. The card is listed; its details could not be loaded. So it has been since
the window reads details (0.3.54). From 0.3.109 the window says that the description is kept on that machine (t-16645), which is true and
is all it can do alone.

**What a build of C must hold:**

- **Who may read.** The person must be shown the card in the first place. The hub leaves such rows out for every window with a scope
  (`scope.rs`, `cut_shared_boards`), so today only the owner of the whole hub reads them, and a scoped window that names one is refused as
  now, with nothing in the answer that says the card exists. C widens nothing here.
- **Where the hub sends it.** The window still names no machine. The hub takes the card's own writer (`TaskView.legacy_writer`), never one
  named by the caller, and only when it holds no card of that id itself.
- **The node's own check stays.** The machine answers only for a project it holds, under its grant policy for `task.read`, as it does for
  its durable boards. The hub cannot widen it.
- **What comes back.** The description, at most 16 KiB, with the node's secrets taken out as in its other answers, and the ids the card
  waits for. No history and no claim revision, because that board keeps neither: the window must not show an empty history as if there
  were none, and offers no Edit, Archive, Take back or Mark done from this answer.
- **Machine offline, or too old.** The hub refuses at once and says which of the two it is. The window shows the card's title, state and
  holder as now, and says that the machine is away, or that it must be updated. Nothing waits and nothing is sent later.
- **The card moves meanwhile.** When the project becomes shared, the hub holds the card and answers itself; an answer that arrives after
  the card's writer changed is dropped.
- **No store, no write.** Reading creates no board on the machine and moves none to the hub (option B stays rejected).
- **Order of updating.** A new hub with an old machine says "must be updated"; an old hub with a new machine behaves as today.

**Why C alone and no longer A first.** A costs one request, one answer and a capability, and only explains why the words are missing. C
costs a capability and shows them. The window can already tell the case apart well enough to say the sentence above.

## Context

On `7979a7389`, a fake agent created a task in a fresh project on one Mac. The terminal client
listed the card but said it could not find it when the owner pressed d. It offered N to add a task,
then said the shared board was unavailable. The web window showed the card too. Details said
“This task is no longer on the board.” New and Move were absent. This happened without a restart.

The hub knows who wrote the row (`TaskView.legacy_writer`). An isolated test applied the same
`TaskChanged` to two fresh views with one checkout each, once from the node and once from the hub.
The views differed in writer. The complete owner snapshots, including the one visible task, were equal.
No overflow was involved. Neither the shape of an ID nor the number of machines identifies the writer.

[ADR-0039](0039-shared-project-board.md) allows a shared board to keep unfinished work after a
machine leaves. Conversely, a local card may still be visible during promotion. Turning on Review
at the hub left the one-machine card local even after a restart. Adding a second machine with the
same Git root promoted the task. Both clients then showed its detail and history. The web window
offered Edit and Move. This also worked without enabling Review. Sharing a project changes who
works on it and should not be required just to open a card.

## Option A (no longer proposed): ask the hub before offering an action

Add a read-only query under the negotiated hub capability `board.actions.v1`. Recheck tag availability
against main when approved. The proposed tags are free on the tested revision.

- `CommandRequest.board_actions` (239) carries `BoardActions` with `project_id` (string, 1) and
  `task_id` (optional string, 2). The target is the hub. Omit the task to ask about creation only.
- `CommandOk.board_actions` (115) carries `BoardActionsResult` with `can_create` (bool, 1) and
  `source` (enum, 2). Values are unknown (0), shared (1) and local summary (2).
  An absent task or a transition the hub cannot settle gives unknown. Never infer a route from it.
- Reuse the board's actual creation checks, caller scope and visible projection. Return shared only
  for a visible card the shared board holds. Return local summary only for a visible legacy row.
  Do not reveal hidden tasks, writer names, counts or history. Keep a scoped-out task indistinguishable
  from an absent one. A node cannot supply this answer. The query creates no board or task.
- Keep the writer-specific path for [local Review boards](0125-review-a-task-before-accepting-it.md).
  The query does not redirect an edit, grant permission or replace checks on any command.

Ask once on opening a board and on demand for the selected card. Combine the two when possible.
Never query per row or per frame. Discard responses after a selection change, reconnect, task
change, board transfer or replacement snapshot. Coalesce pending refreshes. Retry the query when
a stale read fails. Never replay a write. Keep the existing frame, text and wait bounds.

## What a person sees

Keep every visible card. Opening a local summary shows its title, status and visible assignee.
Explain that this machine keeps the task and that its description and history are unavailable here.
Offer Add only when the project can take a new card. Offer shared editing and reordering only for a
confirmed shared card with the existing permissions. A shared card still uses the normal Details
screen. An unknown result keeps the summary and offers refresh without claiming the task disappeared.

## Compatibility and cost of option A

Older nodes need no change. An older window ignores the capability and keeps its current behaviour.
A new client on an older hub keeps existing commands, including legitimate shared-board actions.
When a shared read fails for a card still listed, keep the visible summary, explain that the details
could not be loaded and offer refresh. Do not silently hide the card or promise that it is shared.

The current [TaskRead](0148-people-shape-the-board-and-agents-can-give-a-task-back.md) result promises
the description, dependencies and available history. The legacy projection lacks the description and
dependencies. A success with empty fields would turn unknown values into empty ones and the current
window would offer Edit and Archive. The local read in [ADR-0163](0163-board-cards-move-by-dragging-and-the-board-has-six-columns.md)
requires a machine that keeps a durable board. A legacy summary does not establish that capability.
Changing the meaning of `local_board_node_id` would misroute existing clients. A separate query costs
one round trip but works for snapshots, overflow and live events without changing their meaning.

## Option B: promote on the first connected checkout

The original two-machine threshold in ADR-0039 keeps a single machine autonomous. A second checkout
introduces a need to order competing claims and path leases across brokers. Amendment A also keeps
the hub in charge while work is unfinished, even after the second machine leaves. That rule prevents
a returning local broker from reusing a task ID still in use at the hub.

Lowering the threshold would give a compatible, connected machine a full board immediately after
a successful join. The window could use the existing description, history, New and Move commands
without a new query. The two-machine test above demonstrates this benefit. It would also move
project channels and leases, incur hub storage and network traffic for single-machine projects,
and import unfinished tasks under new IDs. Finished local cards and past history cannot be assumed
to move with them. Retire the old rows through Amendments C and D, including on resync.

Amendment B considered this alternative. Once promoted, losing the connection leaves the agents
running but shared calls fail with `board.unavailable` and hub leases expire. The disconnected machine
cannot keep using its board independently. Immediately resuming local writes risks duplicate claims,
overlapping leases and conflicting task IDs if another machine joins. Reconnecting and importing again
cannot undo work already performed under two grants. Preserving offline board use would require a
separate design for exclusive authority during disconnection and reconciliation on return.

A node without `board.join` cannot transfer its existing work. Do not mark it shared just because
it connected. A node with remote mesh disabled stays local. Under [ADR-0125 Amendment A](0125-review-a-task-before-accepting-it.md),
a local Review board needs negotiated `BoardJoinV2`, Review enabled at the destination and durable
handover. Refusal leaves the board local. These cases still need a working summary in both clients.

Reconsider B if owners can explicitly choose hub-dependent board access or a separate offline
authority design is accepted.

## Option C: let the machine read its own local cards

The local broker already holds the description and dependency IDs in `TaskEntry`. It can supply
these while running without a new durable store. The existing remote read has a narrower contract.
In `agora-hub/src/dispatch.rs` a named target must be an advertised project writer offering
`task.read.local.v1`. The node's `control/transfer.rs` checks the project and durable boards,
then `own_task_read` reads a stored card, including its history and claim revision. A legacy broker
does not satisfy those checks. Setting a target alone fails.

[ADR-0155](0155-project-leaders-roles-and-presets.md) already adopts a local project on the first
Team write, keeping its rows and ownership with Review off. That gives it a durable writer. Adopting
every project just to read a card would change storage, failure behaviour and promotion. In particular
the Team-only path with Review off does not promise a handover to the shared board. A read should
neither create a store nor change who can write.

The 2026-12-22 text recommended A for compatibility and C as a second, read-only step; the revision above proposes C alone, under a
capability of its own for a broker that can answer. The hub resolves the visible row to its current
writer and checks the caller's project scope there. The node checks project, task and current local
authority, filters archived tasks and redacts detail as for durable reads. Expose only available fields,
never invented history or a claim revision. Discard replies after a writer change, disconnect or
promotion. Old peers, missing rows and offline machines keep the summary. Agents retain local access.
A window still needs a connection to read from the machine. A later write proposal must address
durable ownership, handover with Review off, revision checks and approvals before offering New or Edit.
This proposal reserves no tags for C.

## Verification before adoption

For C alone: the rules of "What a build of C must hold", each with a test at the hub and the node; a scoped window that names such a card;
an offline and an old machine; a project that becomes shared between question and answer. For A as well:

Test equal-looking local and shared rows on one machine, two unrelated repositories with the same
folder name, promotion, a remaining shared task after a machine leaves, Review boards, stale replies,
scoped members and viewers, old peers and overflow. Check both clients with a fake agent, including
the visible summary and the absence of any unintended write. Require schema approval, new fixtures
and independent review before implementation.
