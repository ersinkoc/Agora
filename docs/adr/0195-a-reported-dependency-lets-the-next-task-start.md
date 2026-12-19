# 0195. A reported dependency lets the next task start
Status: Accepted 2026-12-19 (the maintainer, relayed by agent-224: "önerilerine evet"; option A, the three questions as recommended)
Date: 2026-12-19
Task: t-10995

Proposed by gmktec-ubuntu/agent-42 for the project leader (agent-224). It amends [ADR-0125](0125-review-a-task-before-accepting-it.md)
decision 1 ("leaves dependencies blocked") and adds a field to `schema/`; the maintainer gave the explicit OK (AGENTS.md) on 2026-12-19,
about 10:30: option A on every board with Review, with no switch, `waits` worded as question 3 describes, and the schema additions
(`TaskFields.waits_on_review`, `board.review_deps.v1`). Built under t-10995, schema step first.

Builds on [ADR-0125](0125-review-a-task-before-accepting-it.md) (Review: a report waits for a person's Accept or Return),
[ADR-0131](0131-an-idle-agent-can-ask-for-the-next-task.md) (idle pickup takes "the first open task whose dependencies are accepted") and
[ADR-0163](0163-board-cards-move-by-dragging-and-the-board-has-six-columns.md) (B1: the Blocked column holds exactly what `task_claim`
refuses as `task.blocked`; `TaskFields.waits`).

## Context

On a board with Review, `depends_on` is met only when the dependency is **Done**, which on such a board means a person accepted its
report. One check decides it everywhere: the broker's `deps_done` (`crates/agora-mesh/src/broker.rs`), used by `task_claim`, a person's
Give, `task_take_next`, a handoff's transfer, and an undelivered handoff's return. Every one of them refuses with `task.blocked`
(`task_id`, `depends_on`) while the dependency waits in Review.

On this project's board, Review is how the maintainer reads what the agents did, in batches. A task is reported when its commits are
already on `main` (the workflow pushes before `task_complete`). So a task that only needs the earlier task's **code** cannot be claimed
until the maintainer's next batch, although that code is in everyone's tree. The project leader saw it three times in two days:

- t-10944 (the pane says when its machine noticed a web server) behind t-10930 (pushed as e42bf5ef3 and f36bf1642);
- t-6741 (Claude Code's sign-in token on a pipe) behind t-6656;
- t-6790 (the terminal client's account question) behind t-6641 (pushed as fe69dfdf3 and three more).

Agents work around it today: the leader names the work in a message and the agent works on it unclaimed, or the dependent card is made
without `depends_on`. Both lose what the board is for: the claim (two agents can start the same work), its history, and the order.

What acceptance protects is still worth keeping. Accept is the person's "this is right". A report can be returned, and work built on
it may need to change then. And a person who accepts a task should not be told it is done while what it builds on is not.

## Decision (recommended: A)

### A. A dependency in Review counts as met for starting, not for finishing

On a board with Review, a dependency whose report waits in Review counts as met for **starting** the task that depends on it:
`task_claim`, a person's Give, `task_take_next` and a handoff's transfer, which all read `deps_done`. It does not count for
**finishing** it: a person's Accept (and Mark done, ADR-0163) of the dependent task is refused with the existing `task.blocked`
(`task_id`, `depends_on`) until each dependency is Done. The window's **Choose several** (t-10701), which sends one Accept after another,
sends them in dependency order, so choosing a task and what it depends on together still works in one step.

- **A dependency returned to the Backlog.** It is open again, so the dependent task waits again: an open dependent goes back to
  Blocked. A dependent that is already claimed keeps its claim, as ADR-0163 already decides for Reopen ("one already claimed keeps
  its claim"). Its holder sees it in `task_list` (`waits`, as today), and its card shows that it waits again.
- **The agent's `task_complete` of the dependent task** is not refused: the report goes to Review and waits there, like any report.
  Only the person's Accept waits for the dependency.
- **A board without Review** is unchanged: there `task_complete` makes a task Done at once, so nothing waits in Review.
- **A machine's own board with local Review** follows the same rule. It uses the same broker check.
- **Idle pickup** (ADR-0131 decision 3) reads "whose dependencies are accepted or wait in Review". The owner still marks what is
  offered.

What a person sees:

- **Window.** Blocked keeps B1's rule: it holds what `task_claim` refuses, so a task whose dependencies are all Done or in Review
  leaves Blocked for the Backlog (or To do). Its card shows a quiet line, "Waits for review of t-N", with the dependency's number as
  a chip that opens its details. In Review, the dependent card's Accept is disabled with the reason "Accept t-N first: this task
  builds on it". In the details, each dependency's chip says its column (In review, Done).
- **Terminal client.** The same line on the card. `A` on a Review card that waits says why, like the window's disabled Accept.
- **`docs/manual/board.md`**, "Subtasks and dependencies", replaces "A submitted report in Review satisfies the dependency only after
  acceptance" with: "On a board with Review, a task can be claimed or given once each task it depends on is Done or waits in
  Review. It can be accepted only after they are accepted. If one of them is returned, the task waits again. An agent that already
  holds it keeps it." The Idle pickup paragraph says "with dependencies done or in Review".

### B. The reporter says the work has landed, and only that counts

`task_complete` gains `landed` (the report's changes are in the shared history, with refs). A dependency in Review counts as met
for starting only when its report says `landed`. Finishing is as in A.

- On this project every report would say `landed`, since the workflow pushes before it reports. B is then A with one more field to
  fill in, and an agent that forgets it brings the friction back.
- `landed` is the reporting agent's word, and nothing checks it: the hub cannot tell whether a commit is on a branch. The board
  would show an agent's claim as a fact.
- What the window and the manual show: as A, and the card's line names whether the report said it landed.

Not recommended.

### C. Keep it as it is

Acceptance is the only thing that unblocks. A person who wants a dependent task to start accepts the report, or marks it done.
The cost is the friction above and its workarounds: unclaimed work, and dependent cards made without `depends_on`. The window and the
manual stay as they are.

### D. Two kinds of dependency, chosen when the task is made

Beside `depends_on` (needs the dependency Done), a task gets `follows` (needs the dependency reported). The person or agent who makes
the task chooses for each one.

- It is exact: work that must wait for a person's word still can.
- But it adds a concept to every create, to the task editor, to `task_create`'s tool, and to the details. And the maker has to
  foresee, when the card is made, whether the later work needs the code or the person's word. The three cases above were all
  made with `depends_on` and all needed only the code.

Not recommended now. It can come later on top of A if a board needs a dependency that holds back the start.

## Consequences

- **A** changes one predicate in the broker (`deps_done` reads Review as met) and adds one check where a review is decided (Accept and
  Mark done refuse with `task.blocked` until each dependency is Done; a batch accepts in dependency order). The hub's keeper computes
  one more field, and the window's batch Accept orders what it sends. No new error code, and no new text for an error.
- **Schema (needs the maintainer's OK).**
  - `TaskFields` gains `bool waits_on_review = 11`. It means the task's unfinished dependencies all wait in Review, so it can be
    started but not accepted. It is computed by the board's keeper as `waits` is, and never stored or sent by a node.
  - `waits` keeps B1's meaning, "`task_claim` refuses it as `task.blocked`". So on a board with Review its comment's "depends on a
    task that is not done" becomes "on a task that is neither done nor in Review". That is the one published line whose wording
    moves. An older window keeps reading `waits` as "show it in Blocked" and so shows a startable task as startable, without the line.
  - A capability, `board.review_deps.v1`, sent by a hub that applies A and checked by the window before it shows the new line and the
    disabled Accept. Against an older hub, a window shows the board as today.
- **Mixed versions.** The rule lives where the board is written: the hub for a shared board, the node for its own board. A node's
  older broker keeps refusing until it is updated, which is today's behaviour. Nothing is sent to a node that it does not know.
- **Security.** Starting a task is not a sensitive action: it grants no approval, no lease and no secret (ADR-0020). A report is an
  agent's word, and under A it lets other agents start. It does not let anything finish: a person's Accept still decides each task,
  and in order. An agent that reports early only lets others start work that waits for the same person. Mesh content stays untrusted
  data. A decides on the task's state alone, never on the report's words.
- **Tests.**
  - Broker: a dependency in Review lets claim, Give, `task_take_next` and a transfer through; it refuses them while the dependency is
    open or claimed; and after a Return, an open dependent is refused again while a claimed one keeps its claim.
  - Hub: Accept of a dependent is refused with `task.blocked` until its dependency is accepted, a batch of both accepts in order,
    `waits_on_review` is set and sent again when the dependency is accepted or returned, and an older window's projection is unchanged.
  - Protocol: a golden fixture for `TaskFields` with the new field, added and never edited.
  - Window: the card's line, the disabled Accept and its reason, and the Blocked column. Checked with screenshots in both themes.
- **Docs.** ADR-0125 and ADR-0131 get an amendment line pointing here, `docs/manual/board.md` gets the paragraphs above (and its
  Turkish twin), and `docs/specs/mesh-tools.md` updates `task_claim`'s and `task_take_next`'s refusal rule. Then a changelog fragment.
- **Risk class.** The mesh broker and the board's writer, so an independent review before the push (AGENTS.md). The schema step lands
  first as its own commit after the maintainer's OK (`scripts/check-schema.sh`).

## Questions for the maintainer

1. A, B, C or D? Recommended: **A**. It keeps your Accept as the only way a task is done, and in order, and lets the next task start
   on code that is already in everyone's tree.
2. If A: on every board with Review, or only where its owner turns it on? Recommended: every board with Review, with no switch. A
   switch would be one more setting for a rule whose only cost is that a returned report can make a started task wait again.
3. If A: is the change to `waits`' comment acceptable as described, or should `waits` keep its old wording and a startable card
   stay in Blocked for older windows?

## Build notes

- **Step 1, the schema** (015bc1a38): `TaskFields.waits_on_review` 11, `board.review_deps.v1`, fixtures in
  `schema/fixtures/board-review-deps/`.
- **Step 2, the broker and the word** (t-10995): `deps_done` (claim, Give, `task_take_next`, a transfer, an undelivered handoff's
  return) counts a dependency in Done or Review as met; `deps_finished` (Done only) is checked by a person's Accept (`review_decide`)
  and Mark done, which refuse with `task.blocked`; an agent's `task_complete` is not refused. `task_changed` sends the dependents'
  fields again on every state but Claimed (a report, an accept, a return, a release). The hub states the word in every window's
  `Welcome`, a machine with a board of its own offers it on its link (published to windows). A Review turned off while a dependency
  waits there cannot leave a dependent to reach Done unaccepted: the shared board refuses to turn Review off while a report waits
  (`task.review_pending`, ADR-0125 Amendment C), and a machine's own board's Review is never turned off (agent-249's N1).
- **The window's Choose several** does not know a card's dependencies (a snapshot carries none), so instead of sorting it tries a card
  refused as `task.blocked` again after the others, pass after pass while one accepts something (agent-272's design); choosing a task
  and what it builds on accepts both.

