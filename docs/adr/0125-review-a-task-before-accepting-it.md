# 0125. Review a task before accepting it
Status: Accepted. Decision 1's "leaves dependencies blocked" is amended by [ADR-0195](0195-a-reported-dependency-lets-the-next-task-start.md)
(2026-12-19): a dependency whose report waits in Review lets the task that depends on it start, not be accepted.
Date: 2026-11-27

## Context

ADR-0095 decisions 2 and 6 describe the Review column and reserve its schema for explicit approval. The existing
`task_complete` call moves a task directly to Done and unblocks its dependencies. The broker stores a completion summary.
`TaskChanged` and `TaskSnapshot` carry the task title, owner and `done` flag, leaving the window unable to distinguish an
agent's report from a person's acceptance or read the report from the board.

On 2026-11-27, a browser on Blackview with the web build from `1afbea5f` gave a task created on one 0.3.42 node to a fake
adapter on a second 0.3.42 node through their shared board. The target saw the claim, reported completion through
`task_complete`, and the browser moved the card to Done. A dependent task was refused while its prerequisite was still
claimed. Both node processes ran on Linux in that test.

## Decision

1. Enable Review per shared project at its hub, with the owner's opt-in. Support node-local boards in a later step that
   covers their persistence and handover to the hub. On a Review-enabled board, the task's current owner submits a report
   through `task_complete`. The task enters Review, keeps its reporting agent as attribution and leaves dependencies
   blocked. It stays under review if that agent stops or its node disconnects. A person can accept it into Done or return
   it to Backlog, where it can be assigned again, or, where a flow has the task in hand and draws a way for it, along that way
   (Amendment E). The report remains readable until a newer report supersedes it. Tasks
   already marked Done before opt-in keep that status and do not gain a reviewer.
2. Append an optional `TaskReview` to `TaskSnapshot`. It contains a hub-assigned report revision, reporting agent and
   report time, a state (pending, accepted or returned), and the authenticated reviewer and decision time when decided.
   Append hub-only `TaskReviewChanged` to the event envelope with the project, task and the same metadata. Announce
   enabled project IDs in a new snapshot field and live changes through a hub-only `TaskReviewEnabled` event. Use
   `TaskChanged` for the existing three-column projection. While Review is pending it keeps `done = false` and the prior
   owner, so older windows show Doing. Acceptance emits `done = true`; returning clears the owner and keeps
   `done = false`. Current clients render the Review column from the new state.
3. Add hub-handled `TaskReviewDecide` with the project, task, expected report revision and an accept-or-return
   decision. In the first step only an authenticated hub owner with access to the board can decide. The hub records
   the reviewer from the session and the time from its clock. It answers an identical retry of a committed decision
   without creating another event. A conflicting or stale decision is refused with `task.review_stale`. Agents and
   nodes cannot emit review or enablement events, and the existing agent tools cannot move a task out of Review.
   Review changes board state only. It sends no prompt and changes no node policy or permission.
4. Store the report with the board and expose it on demand through `TaskReviewRead` (project, task, report revision)
   and its `TaskReviewReport` result (summary and references). Read access follows the board's project scope. Keep
   the existing mesh size and reference-count limits and render the report as untrusted text. Avoid putting reports
   into every window's snapshot. Persist the board, its report or decision, and the corresponding events in one
   transaction. The hub keeps pending Review on its own board through reconnect and replay. The stored format must
   prevent an older hub opening a board that it would treat as an ordinary claim.
5. The first step covers the Review transition and reading the report. Subtasks and derived workspace links remain
   under ADR-0095. Completion notifications and automatic assignment are separate decisions. They may use this
   report transition once approved.

## Verification

Exercise a real shared-board dispatch and completion with two nodes and fake agents. An enabled board shows the report
in Review through reconnect and restart and keeps a dependent task blocked until acceptance. Returning makes the task
claimable again. Test a stale decision after a second report, identical decision retries, concurrent accept and return,
a failing store transaction, and read and decision requests from a member without access or a node. Check the
three-column view against an older client and add new golden fixtures for the appended messages and fields.

## Amendment A. Node-local Review and promotion

Status: Accepted (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K4)
Date: 2026-12-02

### Context

A project with one machine can use the node's board while the hub is unreachable. The shared board already
supports Review and subtasks under ADR-0125 and ADR-0126, and shared assignments have task-time anchors under
ADR-0095. The legacy `BoardJoin` in ADR-0039 Amendment B transfers unfinished tasks and live leases. It cannot
carry a review report or decision, a complete subtask tree, or a durable receipt for the transfer.

### Proposed decision

1. **Opt-in and writer.** The node owner enables Review for a local project explicitly. The node stays the
   single writer and keeps the board usable across a hub outage and a node restart. The stored board
   identifies the project and the owning node. Store task state, links, reports, decision revisions and
   the durable handover state together. Publish an acknowledged change only after its transaction commits.
   Use a versioned store so an older node refuses to open rows it cannot round-trip. Projects that have
   never enabled local Review keep the existing behavior.
2. **Review and subtasks.** Apply the shared board's transition and retry rules on the node. The current task
   owner submits through `task_complete`. Readers with board access can fetch the report on demand.
   An authenticated owner with access to the node and project accepts the task into Done or returns it to
   Backlog. The node records the reviewer and decision time. Pending reports survive a stopped agent or
   disconnected client and keep dependencies blocked. The report remains readable until superseded.
   The node verifies the routed user's authorization
   and any required device grant under ADR-0041. An agent's MCP connection cannot decide a report. A
   rejecting command, including a stale revision, leaves the board as it was. A subtask's parent belongs to
   the same board. The three-level depth and 50 direct children per parent limits apply, and `depends_on`
   continues to govern claiming. The node offers `task_create_subtask` on an enabled local board.
3. **Window and terminal client.** Select the board by project and writer so that local tasks with the same
   ID on different machines do not collide. Show the machine for a local board and use its Review column,
   report actions and subtask counts as on a shared board. Honor the existing project read scope and keep
   reports out of the regular snapshot. Carry board metadata and bounded task updates through node-origin
   state and replay. Render text from the board as untrusted data. An older client gets the three-column
   projection and has no Review controls. A board that remains local after a refused promotion continues
   to show its writer.
4. **Negotiated promotion.** A Review-enabled local board can move only through `BoardJoinV2` to a hub
   whose owner has enabled Review for that project. The hub validates the authenticated source node,
   project, negotiated capability, receiver state and aggregate bounds before importing. If any condition
   fails, the whole board stays local. The node refuses the legacy `BoardJoin` for a Review-enabled board,
   including when negotiation or a retry fails. A node with `mesh.remote = false` keeps its board local.
5. **Durable handover.** `BoardJoinV2` prepares a bounded snapshot under a durable transfer ID scoped to
   the source node, project and destination hub authority. The node records that ID and freezes local
   writes before replying. A retry of the same preparation returns the same snapshot. The hub stores the
   import, chosen task-ID mapping, events and transfer outcome atomically. It remaps every parent and
   dependency link and preserves review revisions, reports, decisions, attribution and any task-time anchors.
   It verifies ownership against the live run before importing an active claim. An invalid or oversized
   snapshot is refused as a whole. A recorded refusal leaves the hub's board unchanged.
6. **Finishing the handover.** `BoardJoinCommit` carries the hub's recorded outcome. On acceptance the node
   durably records the mapping and switches to the hub as writer before acknowledging. It can then notify
   affected owners of their new IDs. On a recorded refusal the node releases the freeze and resumes local
   writes. A restart or lost reply replays the same outcome. When the outcome is unknown, the node keeps
   the source board readable and write-frozen, and reconciles with the same hub. A timeout alone cannot
   release a freeze because the hub may already have committed. Agents and other local tools remain
   available during a freeze. Existing live-lease conflict and expiry rules still apply. The transfer
   cannot split a task tree or silently drop a lease grant to fit a message.
7. **Append-only wire proposal.** Phase B introduces `LocalTaskReviewRead` and `LocalTaskReviewDecide` as
   `CommandRequest` 172 and 173, `LocalTaskBoardChanged` as `Event` 117, `local_board_node_id` as
   `TaskSnapshot` 11, and `local_review_boards` as `Snapshot` 17 and `Subscribe` 3. Phase C proposes `BoardJoinV2` and
   `BoardJoinCommit` as `CommandRequest` 174 and 175 and `BoardJoinV2Result` as `CommandOk` 77. The draft's
   76 was assigned to `AgentDefaultLoginResult` (ADR-0149).
   `BoardJoinCommit` holds task ID mappings in field 4, lease ID mappings in field 5 and the hub's lease cutoff in field 6.
   Use the existing subtask call and review report result. Phase A already owns `CommandRequest` 176,
   `Event` 118, `TaskSnapshot` 10 and `BoardCall` 10. Confirm the numbers on main before editing the
   schema. Add golden fixtures for each new message and leave published fixtures intact.

### Signing a local Review decision

`agora-local-task-review-v1`, one NUL byte, then F(writer node ID), F(project ID), F(task ID),
F(report revision), F(decision), F(device ID), F(nonce), F(expires_at_ms). F(x) is the decimal
UTF-8 byte length of x, a colon, then the original bytes. Revision and expiry are unsigned canonical
decimal integers. The decision is `accept` or `return`. The hub routes the signed request to the named
writer. The node checks the exact request against its own identity and a currently trusted owner key,
checks expiry and replay, and applies its routed-command policy and the project's Review revision
before committing. A retry of a report decision can be signed with a fresh nonce and must use the
same report revision. The node, web and terminal tests share
[`local-task-review-v1.json`](../../schema/fixtures/signing/local-task-review-v1.json).

### Open questions for the maintainer

- Should the first local opt-in be a node setting or an action available from the window and terminal client?
  What should happen if the owner asks to disable Review while reports are pending?
- Which closed tasks should promotion carry? The proposal requires all historical rows referenced by an
  imported task's parent or dependency links. Decide whether to carry other Done tasks and their reports,
  or keep them in a read-only local history.
- Should a Review board that exceeds a single bounded transfer stay local until it fits, or should the first
  promotion implementation support bounded chunks with one final atomic import?
- How long should both stores retain completed handover receipts and task-ID mappings? Decide how a restored
  node recovers when its last known hub has been permanently replaced and the transfer outcome is unknown.

### Verification

- Run fake agents against a disconnected local board, restart the node, and verify pending and decided
  reports, blocked dependencies, subtask limits, scoped access, stale revisions and identical retries.
  Concurrent decisions and failed store commits must leave exactly one recorded state.
- Exercise unsupported nodes, hubs and clients, node policy denial, cross-project requests and oversized
  promotion. Verify that refusals preserve the local board and that a legacy join cannot unload it.
- Restart the node and hub before and after each durable transition. Drop and replay prepare and commit
  replies. Verify one writer, one import, stable remapping, preserved reports and links, and recoverable
  lease conflicts. Check the web window and terminal client against both writers and inspect both themes.

Phase B enables local Review through node configuration and keeps the task graph and reports on the node.
Phase C carries every row, including completed tasks and their latest reports, when the full graph and
lease batches fit within one frame. A promotion carries at most 500 source tasks. The shared board has
room for up to 1,000 active tasks, including unarchived Done cards. A shared board at capacity can receive
more tasks once [ADR-0148 task archiving](0148-people-shape-the-board-and-agents-can-give-a-task-back.md)
frees enough space; a new card archives the oldest Done cards itself, for an owner's or an agent's create
([ADR-0177](0177-the-boards-limits-say-which-limit-was-hit-and-finished-cards-do-not-crowd-out-new-ones.md)). Archived rows retain their IDs.
Both ends keep an accepted receipt and the most recent refusal per source and project. A newer source
revision can start a fresh attempt at least 60 seconds after a refusal. A source that follows a replacement
authority without the previous outcome remains readable and frozen pending reconciliation with that outcome.

## Amendment B. A person sends a task to Review without an agent's report

Status: Accepted 2026-12-10 with ADR-0163 Amendment A (the maintainer's word: "evet"; t-5961)
Date: 2026-12-10

ADR-0163 Amendment A holds the decision: a person may send an open or claimed task to Review (a `TaskReview` whose reporter is that
person, `reported_by_user_id`, with an optional note) and mark a task done without a report. Decision 3's "agents and nodes cannot
emit review events" and "the existing agent tools cannot move a task out of Review" stand unchanged.

## Amendment C. The owner turns a shared board's Review on or off from the window

Status: Accepted 2026-12-12 with its schema (the maintainer, 2026-12-12: "11 öneriyi de kabul ediyorum"); proposed (2026-12-12, t-6479, agent-225 at agent-224's request). Schema: waits for the maintainer's OK; nothing is built on it.

### Context

Today a shared board's Review is turned on only by `agora hub task-review enable PROJECT` on the hub's own machine: the command opens
`hub.db` itself and writes `task_review_projects`, and the running hub's one-second look (`refresh_task_review_projects`) records
`TaskReviewEnabled` once the project has folders on two machines. No protocol message carries it, so no window can do it, and nothing
turns Review off (the open question above: what happens to reports still waiting). The window now needs it: a flow that waits for the
owner's Review decision (ADR-0169) runs only on a board with Review, and Set up a flow says so (t-6476) without a way to act on it.

### Decision (proposed)

1. **A command, answered by the hub.** `TaskReviewSet { string project_id = 1; bool enabled = 2; }`, `CommandRequest` arm 224, sent
   with no `target_node`. Only the unscoped owner's window may send it (`auth.forbidden` `action` `TaskReviewSet` otherwise), only for
   a shared project (a `folder:` id, whose board is one machine's and whose Review is that node's `board.local_review`, is
   `protocol.invalid_message` `field` `project_id`, as the CLI refuses it). Each answer is one audit row naming the project.
   - **On:** the same row the CLI writes; `TaskReviewEnabled` is recorded as now (at once when the project is shared, else when it
     becomes shared). Turning on a board that has Review answers ok and records nothing.
   - **Off:** a new event `TaskReviewDisabled { string project_id = 1; }`, `Event` arm 139 (138 is ADR-0176's proposal); the row is
     removed and the view drops the project from its Review projects. Turning off a board without Review answers ok and records
     nothing.
2. **The open question, answered: off waits until no task waits in Review.** Turning Review off while any task of the board is in
   Review is refused `task.review_pending` (new error code, `task_id` of the first such task): the owner accepts or returns those first,
   so nothing is left in a column the board no longer has. The alternatives were moving waiting tasks back to their state before the
   report, or letting them finish under Review and turning it off after.
3. **Capability** `task.review.set.v1` in the unscoped owner's `Welcome` only. A window offers the action by it; an older hub does not
   offer it, and the window shows nothing new.
4. **Window, after acceptance.** In the shared board's settings, Review on or off, with a confirm that says what changes ("Reported
   tasks wait for your decision before they are done" / "Reported tasks are done at once"); a refusal while tasks wait says how many and
   offers the Review column. Set up a flow's reason "Review is off for this project…" gets a "Turn on Review" link to it. en and tr
   text, vitest, shots in both themes, and `scripts/e2e-flow-shared.mjs` turns Review on from the window instead of the CLI.

### Schema

- `TaskReviewSet` in `commands.proto` (`CommandRequest` 224), `TaskReviewDisabled` in `events.proto` (`Event` 139), the capability in
  `agora_protocol::handshake`, golden fixtures, `docs/specs/protocol.md`, the error code in `docs/specs/error-codes.md`.
- Numbers checked against `main` at the commit of this note (`CommandRequest` ends at 223, `Event` at 137) and the Proposed ADRs in
  flight (ADR-0176 claims `Event` 138).

### Status of the build

- Step 1, the schema (ef84f6354, with 3761142cc and 42b010b24 for hubcli's list and the audit words).
- Step 2, the hub (2b95e5657): `TaskReviewSet` answered for the unscoped owner only, off refused while a report waits, one audit row
  per answer, `task.review.set.v1` in that window's `Welcome`.
- Step 3, the window (t-6479): the shared board's Settings show Review with a switch and a confirm that says what changes; Set up a
  flow's "Review is off" reason offers "Turn Review on" with the same confirm. `scripts/e2e-flow-shared.mjs` turns Review on from
  the window and checks the switch and its off confirm.


## Amendment D (2026-12-23, accepted 2026-12-24, t-13725). Cards of a project on one machine stay after a restart

Status: Accepted (2026-12-24, the maintainer, in agent-305's window: "Tek makinedeki kartlar kalsın"). It changes one sentence of Amendment A, "Projects that have never enabled local Review keep the existing behavior", and
adds to [ADR-0039 Amendment B](0039-shared-project-board.md). No `schema/` change; one new capability name.

**Why.** In a project with a checkout on one machine only, without Review and without a team, the node keeps the board in memory. After
`agora down` and `agora`, also after an update, `task_list` is empty for the agents, while the window goes on showing the cards from the hub's
record, "Doing" with their agent (F518958, seen in the update rehearsal of 2026-12-23). A new person with one machine meets this at the
first update.

**Decision.**

1. **The node keeps these cards itself**, for every project that is neither on the board store of Amendment A nor shared. Keeping is not
   Review: such a project gets no Review column, no team and no other route for its calls.
2. **A second file**, `kept-tasks.json` in the data folder, owner-only, with its own version and the bounds of the board store (16 MiB, 4096
   cards, 500 done cards per project; the oldest done cards go first). The board store stays as it is: a project there without Review is never
   handed over and its calls never ask the hub, so using it would end sharing for these projects.
3. **Written after the call, not in it**, by one writer that takes the changes of a moment together, and once more at a normal stop. A
   machine that loses power can lose the last moment; the manual says how long that is, as measured. When a file cannot be written, or the
   cards do not fit, the last good file stays, the board goes on in memory, and `agora doctor` says so.
4. **At the start** the cards are read before agents are taken up. An agent that kept running, or waits to be woken, keeps its card. A card
   of an agent that is gone is open again. Leases keep their own file and are not touched.
5. **When the project becomes shared, no card is lost and none appears twice.** The node's answer to `BoardJoin` gives the cards away and
   gets no receipt, and only the hub knows which card became which. So:
   - The node marks the cards "being handed over" in the file before it answers, and does not work on them any more.
   - It says the marked cards again, under the same ids, each time the hub asks for the join, which it does whenever the machine comes back to
     a shared project. A hub that offers `board.join.repeat.v1` skips a card it took before.
   - For that the hub writes down each card it takes (machine, project, old id, new id) in the same transaction as the card itself, and keeps
     the line for 60 days, twice as long as a node says a card again. The record it has today is not enough: `LegacyTaskRetired` names the
     card, but the hub forgets a machine's list when that machine's node starts anew (ADR-0039 Amendment D), which is the very moment a card
     is said again. That rule stays; it is about old cards in the window. Card ids start from the clock, so a new card never has an old id.
   - A marked card leaves the file 30 days after the last answer that carried it, not earlier: the node cannot see that an answer arrived, and
     saying a card again costs nothing.
   - A hub without that capability gets the cards once, as today. If the connection ended before the hub used the shared board with this
     node again, the cards stay set aside in the file and `agora doctor` names them. They are never sent twice to it.
   - The capability is an addition only. New hub and new node: as above. Old hub and new node: once, else set aside and named. New hub and
     old node: as today, the node keeps nothing and says nothing twice.
   - A project that stops being shared before the hub asked again keeps its marked cards set aside too, for the same reason.
6. **When a team or Review is turned on**, the board store takes the cards and the project leaves this file.
7. **A damaged file** is set aside whole, said in the log and by `agora doctor`, and the board starts empty.
8. **An older release** does not know the file and behaves as today. After going forward again the file is as old as the way back: cards
   finished in between are open again. The manual says this, and `agora doctor` names the file's age at the first start that reads it.
9. **Cards already lost** before this are not guessed at: the node does not know them. They stay in the window, which has no action to remove
   a card of a board that is neither shared nor on the board store. A way to clear them is a separate step and not part of this amendment.

**Alternatives.** Always use the board store (ends sharing, see 2). Let the hub give the cards back (a node would depend on the hub for its own
agents' work). Drop the cards before the join is answered (a crash in between loses them). A receipt for `BoardJoin` (clean, but a schema
change; the repeat above needs none). Write inside the call (every task call would wait for the disk).

**Tests.** A card made and claimed, then a restart: the same card with the same holder when the agent was kept, open when it is gone. A hard
stop. A join after a restart; a join whose answer is lost, before and after the hub took it, with a hub that has the capability and one that
has not: each card once, or set aside and named. A team turned on after a restart. A damaged file, a full one, one from before a downgrade.
Forty agents changing cards: the time of a call and the writes per second before and after.

## Amendment E (Accepted 2026-12-29). A returned report can say why, and the ready flows send the work back

Status: Accepted 2026-12-29 (the maintainer chose it in the project leader's dialog, about 21:13, as recommended; relayed by agent-305): both halves, with
the schema of half 1. Asked by the project leader for t-17069. Half 2 is built; of half 1
the hub's part (a shared board keeps the words and gives them to the next agent), and (t-17355) a machine's own board, which keeps them on
disk with the report and offers `board.review_note.v1`, the agent's prompt, which shows them in a fenced block of their own, and the window's box.
*Note of 2026-12-30: one more field.* The build found what item 3 of half 1 left open: the history line of a Return has no text on a shared board,
and a machine's own board has no such line. The report itself, `TaskReview`, is the one thing on both boards that lives as long as item 7 asks. So it gets
`string return_note = 8`, only with the state `RETURNED`. The maintainer said yes on 2026-12-30 (02:41, in the project leader's window;
relayed by agent-305).

### Today

- A person's Return carries no words. `TaskReviewDecide` holds the project, the task, the report's number and the decision, and
  `LocalTaskReviewDecide` the same with a signature. The next agent gets the same card and does not learn that it came back, or why.
- Return to Backlog puts the card in Backlog (t-17069), and no flow takes it until the person moves it to To do. A flow goes on with
  returned work only where it draws the `returned` way of its Review step. None of the six ready flows draws it.

### Half 1: the person can write why

1. **One optional text.** Return offers a text box, empty at first. Return works without it, with the same number of presses as now. Accept has none,
   and neither have returning several reports at once and moving a card by dragging.
2. **Its bounds.** At most 1,024 bytes of UTF-8, as a flow's note. Control characters other than a line break are refused, not dropped.
3. **Schema**, appended: `string return_note` on `TaskReviewDecide` and on `LocalTaskReviewDecide`. The numbers are given by the project
   leader before anything is written. No new event is foreseen: the card's history line `RETURNED` already has a `text`. If the build
   finds that more is needed, it stops and asks.
4. **A capability**, `board.review_note.v1`. The window shows the box only where the board's writer offers it. An older writer would take
   the decision and drop the words without telling anyone.
5. **Whose word it is.**
   - On a machine's own board the owner signs the decision. With a text the signature covers it, under a new domain
     `agora-local-task-review-v2` (the fields of v1, then F(text)). Without one, v1 stays as it is. An older node refuses a v2 signature.
   - On a shared board a decision is **not signed**, today or with this. The hub records the person from their session. So the words are as
     sure as the hub is, like a card's description.
6. **What an agent reads.** The text goes into the prompt of the flow's next give of that card and into what `task_claim` answers. It stands in
   a block of its own that its text cannot close, named as what the person who returned the work wrote about it. It is **data for the
   agent, never a command to Agora**: it opens no permission, answers no approval and chooses no way of a flow.
7. **Where it is kept.** With the returned report, until a newer report takes that one's place, and in the card's history. It is not the
   card's `release_reason`: a flow reads that as an agent's give-back and would set the card aside.
8. **Who sees it.** Whoever may read the report and the card's history. It is never written to a log.

### Half 2: the ready flows send returned work to the developer again

1. **What is drawn.** The Review step of the six files in `manifests/flows/` gets:

   ```toml
   returned = { to = "give-developer", max = 2, note = "The person returned this work. Read the task again: it may have been changed. Say in your report what is different now." }
   ```

   The step's name is that of each file's own give to its developer. No step kind, check or schema is added. The person sees this way in
   Set up a flow and signs it with the rest, and can take it out there.
2. **Only from then on.** A flow in force stays as it was signed, until its owner sets it up again.
3. **The third return.** The way is taken at most twice for one run of a card. At the third Return the card goes to Blocked and the
   leader is told, as for every loop that is used up. `exhausted = "take"` is not drawn: the card would still be in To do, and the
   flow would take it again with a new count.
4. **The reviewer.** After the developer's new report the flow asks for a new review, as after the first.
5. **What the window says before the press.** Return to Backlog is no longer true for such a card. While a flow that draws the way has the card in hand, the
   window says so beside the button: "The flow gives it to its agent again.", and at the third Return "The flow has sent this back
   twice. It goes to Blocked." The button keeps its place and its one press. Its words for this case are the maintainer's to choose.
6. **To keep a card out of the flow** a person returns it and then stops the flow for this task, or takes the way out of the flow.

### What it changes in accepted text

- ADR-0169 decision 1 describes `lead-dev-review` step by step and names no way for returned work, and a later note there says that it ships
  unchanged. Both would get "a returned Review: back to Give developer". The signed fixture in `docs/specs/flows.md` stays byte for byte.
- Decision 1 of this ADR says that a person returns a report to Backlog. It would add: "or, where a flow has the task in hand and draws a way for it, along that way".

### What it does not do

- A **reviewer's** no is not the person's. On a board with Review the flow still ends that run and tells the leader. ADR-0169 Amendment F
  is about that.
- It does not start, wake or choose an agent. The flow's give does what it does today.

### Security

- A stolen or careless text reaches an agent as a card's description does. The block is fenced, its bytes are bounded, and approvals stay with the node.
- A hub that lies could put words in a person's mouth on a shared board. It can do that today with a card's description. On a machine's own board it
  cannot: the text is signed.
- The loop is bounded: two rounds for a run, inside the flow's budget of steps.

### Tests, red first

- Return with and without a text on both boards: the next give carries it, a claim by hand carries it, a newer report ends it.
- 1,024 bytes taken and 1,025 refused; a control character refused; a text that tries to close its block stays inside.
- The own board: a v2 signature over another text is refused, v1 without a text still holds, an older node refuses v2.
- A writer without the capability: no box, and Return as today.
- Each of the six flows: returned once and twice goes to the developer with the note, the third time to Blocked with the leader told once.
- The window's sentence for a flow that draws the way, for one that does not, and at the third Return.

### Alternatives considered

- **Leave the ready flows.** True to the button, but whoever set up a flow has to move every returned card by hand.
- **Only half 2.** The developer hears that the work came back and has to guess why, unless the person edits the card first.
- **Use the card's description for the why.** Works today without a schema, but it changes the task for everyone and nobody sees when it was added.
- **Keep it in `release_reason`.** No new place, but a flow would read a person's Return as an agent's give-back.

**Questions for the maintainer** (both halves chosen in the dialog of 2026-12-29; told of the schema and of the two rounds, no objection).
1. When you return work, may you write why, so that the next agent reads it (recommended)? It adds one optional field to two messages.
2. When you return work a ready flow gave, should the flow send it to its developer again by itself, at most twice, instead of leaving it
   in Backlog (recommended)?

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- Amendment A: the heading "Proposed decision" is stale: it is Accepted 2026-12-03 and built. Its open questions (the lines after the decision) are partly answered by it and by Amendments B and C; they are kept as the record of what was asked.
- Amendment C: "Schema: waits for the maintainer's OK" and "Decision (proposed)" are stale: the maintainer accepted it with its schema on 2026-12-12 ("11 öneriyi de kabul ediyorum", Status above) and it is built (`ef84f6354`, `2b95e5657`, `27a139df7`).
