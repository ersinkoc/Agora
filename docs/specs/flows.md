# Flows: the TOML format (ADR-0169)

Status: format 1, defined with the schema step (t-6001). The parser and validator, one shared implementation for the board's writer and
the node with no I/O, are built (step 2, t-6002: `agora_core::flow::parse`); the runner comes with step 3 and a node's checks with step
4 (the run itself is built, S4a). A node's own board takes and stops a flow (S3b-2) and drives its runs (S3b-3a, below) with their
gives (S3b-3b) and checks (S3b-3c), and its cards show their run (`LocalTaskBoardRow.flow_run`, S3b-3c). It offers `flow.v1`, and
`flow.give.v1` and `flow.check.v1` under its policy, so the owner's window sets up and stops a flow on it through the hub (S3b-3c). The hub
takes and stops a shared project's flow (S3d-1a) and tells the machines that agreed on `flow.shared.v1` (S3d-1b); it runs it
(S3d-2b, [The hub's runner](#the-hubs-runner-of-a-shared-project)), and offers `flow.v1` to the unscoped owner's window, which sets
up, watches and stops it from the shared board's Flow page (S3d-5); each card in its run shows the run line, from the hub's
`TaskChanged.flow_run`.

A **flow** is a small declarative graph for one project: which task to take, whom to give it to, what to wait for, which check decides
whether the work goes on or goes back, and what to tell whom. It is data, not code: no expressions, no variables, no general language
(ADR-0169 decision 1). The same TOML is a file in a repository (`.agora/flows/<name>.toml`, for review and history) and the `flow` bytes
of the owner's signed `FlowStatement` (`docs/specs/protocol.md` "Flows"). **A file is never run as it is**: only the exact bytes the
owner's device signed run, and a changed file is a new version (a new `flow_sha256`) that must be enabled again.

## The document

UTF-8 TOML, at most 64 KiB. Unknown keys are refused, so a flow written for a later format is never half understood.

| Key | Type | Meaning |
|---|---|---|
| `format` | integer | `1`. A later format is a new number; a parser refuses a number it does not know. |
| `name` | string | 1 to 64 of `a-z 0-9 . _ -`, starting with a letter or digit. Equal to `FlowStatement.name`. |
| `slots` | array of strings | The role slots the flow gives to, each a name as above, without repeats. The owner binds each to a team role or to one agent when enabling the flow (`FlowStatement.bindings`); every slot must be bound. |
| `at_once` | integer, optional | How many cards the flow carries at once, 1 to 16; without it 1. See [Several cards at once](#several-cards-at-once). |
| `steps` | array of tables | The steps, in order; the first one is where a run starts. 1 to 64 steps. |

Every step has `id` (a name as above, unique in the flow) and `kind`. Where a step goes next is an **edge** (below).

| `kind` | Keys | Does |
|---|---|---|
| `take` | `column` (`todo` by default; or `blocked`), `label` (optional), `next` | Picks the next task of the column, with the label when given, by the board's order (rank, priority, creation, ADR-0148). `todo` is To do only: a card in the Backlog is nobody's yet, whoever made it, and an agent's new card starts there (t-15684). With none to take, the run waits for one. Each take starts a new task's run and counts against the budget's `tasks`. On a machine's own board see [Running a flow on a node's board](#running-a-flow-on-a-nodes-board). |
| `give` | `slot`, `next` | Gives the task to a running agent bound to the slot at the current team version, as a leader's give (ADR-0155): the task open and not blocked, the reviewer not an author. |
| `wait` | `for` (`reported`, `given_back`, `review_decided`), `seconds` (optional), `next`, `given_back` (optional edge), `timeout` (optional edge) | Waits for a board fact the writer committed: the holder reported the task (`done` or Review), gave it back (`blocked`), or a person decided its Review. With `seconds`, after that long it takes `timeout`. A task given back while the step waits for `reported` takes `given_back` (by default: move the card to Blocked and tell the leader; work already reported stays in Review or Done, and the leader is told all the same). A `wait` for `given_back` without `seconds` ends the same way when the card is reported. |
| `check` | `argv`, `dir` (default `.`), `timeout_s` (default 600, at most 3600), `env` (optional table), `metric` (optional), `next` | Runs one command on the task holder's machine, in its checkout (decision 4). `argv` is the program and its arguments (1 to 64 strings, no shell). `dir` is relative to the checkout and never leaves it. `env` adds variables (names `A-Z 0-9 _`) to a clean environment of `PATH` and `HOME`. The outcome is true for exit status 0, or, with `metric = { after = "<text>", at_least = <number> }` (or `at_most`), when the number that follows the last `after` text in the output is within the bound; no such number is false. The next step must be a `branch`; its `next` edge follows the same loop budget and carries its `note` like any other edge. |
| `branch` | `if_true`, `if_false` | Goes one way on the check before it being true, the other on false. |
| `move` | `column` (`todo`, `doing`, `blocked`), `next` | Moves the card; `doing` is refused at enable, since a card is Doing only by a give. A flow never moves a card into Done past a Review or out of Review (ADR-0163). On a machine's own board, To do and Blocked are a card given back without or with a reason ([Running a flow on a node's board](#running-a-flow-on-a-nodes-board), t-6003 Q2 and Q9). |
| `message` | `to` (`leader`, `person` or a slot), `text`, `next` | Sends the fixed `text` (1 to 1024 bytes) as the flow's notice: to the project's leader, the person who enabled the flow, or the agents bound to a slot. |
| `ask` | `for` (`review` or `go_on`), `text` (with `go_on`), `next`, `returned` (optional edge) | Waits for a person: the task's Review decision (ADR-0125: only a person accepts or returns it), or a plain "Go on?" card with `text`. Accepted (or Go on) takes `next`; returned (or Stop) takes `returned`, by default ending the task's run. |

A flow has no step that accepts or returns a Review, answers an approval, starts or stops an agent, changes a role or edits a task's
text (decision 3).

## Several cards at once

With `at_once` above 1 (ADR-0169 Amendment G) each card in hand has a run of its own, and the runs go in turn, one step each.

- **The flow takes a card only for a free hand**: fewer than `at_once` cards are in hand, and an agent of the slot of the first `give` after
  that `take` runs, carries no card and is not in a turn. A card that waits for such an agent comes before a new one. With no `give` before
  the next `wait` or `check` the number alone decides.
- **An agent carries one card of the project's flows at a time**, as developer or as reviewer. A run whose slot has only busy agents waits,
  the oldest first; after ten minutes the leader is told once. Of two flows the one enabled first goes first. Words that somebody left in
  the agent's box hold a task up like a turn that is still going on. After 15 minutes the task is given back; a flow then asks another agent
  of the slot.
- **Where the work goes next is stored before its give is made** (t-18359), on both boards and with any `at_once`: a run that a decision, a
  no or a card given back moved to a `give` of the task is written at that `give`, once, with the steps it took in the card's history. The
  give is the next step, in the same pass when somebody can take it. While it waits, the card shows that step and not the review before it,
  the ten minutes count, and a restart keeps the decision. When a reviewer leaves without a word,
  both cards show the give while another reviewer is sought. The leader's ten minutes start when the board first sees that wait,
  clear when someone takes the review and start afresh after a restart. The run stays at the review's own `wait` so it still sees
  the person take over the review.
  Nobody else claims the card while the flow runs. One that an agent of the slot took while the flow was stopped or its card paused goes on
  with that agent when the flow is started again. That agent gets no prompt, so the give's note does not reach it; the person's reason and
  the check's output stand on the card.
- Work sent back goes to the agent that wrote it when that one is free, else to the next free one. A review waits for an agent of its slot that
  did not hold the work, also while only the author is free.
- `tasks` and `checks_per_hour` are counted over all cards, `steps_per_task` for each. A card in hand goes on when `tasks` is used up; only
  no new one is taken.
- **A pause is the card's own**, and a paused card still counts as one in hand. When every card has paused and the flow can take no more (no room
  for another, its tasks used up or its time over), the leader gets one notice that names each card and why.
- Stop for this task ends that card's run; Stop ends the flow for all of them.
- **Each machine counts too**: a give is answered `mesh.rate_limited`, and made again later, while `at_once` other agents there are at work for
  the flow.

A program that does not know the key refuses the file (`unknown_key`). A flow in force on a hub that is put back to such a version stays
Enabled there, gives nothing and tells nobody.

## Edges

An edge is either a step id (`next = "tests"`) or an inline table:

| Key | Meaning |
|---|---|
| `to` | The target step's id. |
| `note` | Fixed text (at most 1024 bytes) appended to the task's history and to the text given to the next agent, marked as the flow's note. |
| `tail` | `true` to add the failing check's output tail (at most 4 KiB, redacted by the node) after the note, marked as untrusted output. |
| `max` | For a back edge: how many times a task may take it in one run, 1 to 10 (default 3). |
| `exhausted` | For a back edge: where to go once `max` is used up (an edge itself, not a back edge). By default the card moves to Blocked and the leader is told. |

A card counts as **sent back** when a back edge that judges the work leads to a give: a failed check, a give-back, a person's return. Time
running out judges nothing: a `timeout`, and a message or a move only timeouts lead to, such as a reminder on the way back to its wait
(t-15675). Work reported after a reminder gets its review like any other. When a `branch` stands before its `check` in the file, the two
edges together count as sent back when the branch's own edge goes back (including `if_true` sent back on purpose) or when a failed check
lands before the `check`; a passed check whose `if_true` edge moves forward from the `branch` goes on to the review even if its target
stands before the `check` (t-15905).

**The person may decide before the flow asks.** An Accept or a Return of the work that comes before the run reaches its `ask` stands: the
run gives and checks nothing more, goes to the next step ahead that waits for that decision and takes its way there, or ends when there is
none. A Return that comes while a check is out decides the way too, whatever the check answers. If an Accept or Return
leaves the check without a holder, the decision still counts even if the check times out before its machine notices.
A decision is read at once by a `wait` for
`given_back`, also one with `seconds` (t-17137). The same holds for a decision that comes after a no to that report (a failed check, or its
reviewer's) and before the flow gave the work again, also when it was the last no the edge's `max` allows: then nothing is blocked and the
leader is not told (t-17882). The step it left undone stands in the card's history as `decided_before`, never as passed (t-15675). The same holds while the
work's review is still out: the run goes on in the same pass and does not wait for the reviewer (t-15781). An agent that already works on
the review keeps that card; its later report takes the person's decision and its later no moves nothing. On a machine's own board a give
of the review that is not typed yet is taken back; on a shared board a give already carried to its machine stays with its agent. A review
card of the flow's that nobody holds is closed (archived; on a machine's own board, which keeps no archive, it is finished and stands under Done, t-18374; so is a review the person archived there while it waited) once the person decided the work or a newer review of it is there. One given back
with a reason on returned work stays for the give that sends the work back, which takes the reason along and closes it. That give may be
in a later run (t-17069): with no `given_back` way the reviewer's no ends the run, the person returns the work and puts it in To do, and
the flow takes it anew. It counts as the same flow by its **name**, not its version: a flow the owner set up again under its name goes on,
and one under another name says nothing of that review. When another flow had the card in between, the newest review of the task is not that
one, or the reviewer gave no reason, nothing is taken along. The board does not keep which report a review was made
for: when an agent the person gave the card to by hand mended it in between, the reason goes along all the same.

**A card the person returns or takes back is in the Backlog** (ADR-0163, t-17069), also one a flow took from To do, and no flow takes it
until the person puts it in To do. One case stays as it was: a flow that has the card in hand and draws a way for returned work (the
`returned` edge of its `ask`, or the `next` of its `wait` for `review_decided`), or for a card given back (the `given_back` edge of its
`wait` for `reported`, or the `next` of its `wait` for `given_back`) when the person takes it back, that gives or moves the card before the next `take`. That run goes on with the card,
which stands in To do until then, also while the flow is stopped. A give the board takes back by itself, because it never reached its agent,
leaves its card in To do. So an open card that a flow took from To do and that stands there no more is the person's, at whatever step the run is
(t-17137): the run ends, and a failed check, a time that ran out or a way drawn for something else gives it to nobody. A way that only tells of
it (a `message`) is followed whole first, each step of it, and the card stays in the Backlog. An agent's reason on the card changes none of
this: a card the agent gave back and the person then put in the Backlog is not given, checked, moved or blocked (t-17210). Nor is an agent's
no the person's Return: a card given back with a reason at an `ask` for a review, or at a `wait` for `review_decided`, never takes the way
drawn for a Return. It goes to Blocked and the leader is told. The person's Return takes an older reason off the card.
With Review on, a card is one the person returned only when the board says so of a report made since the run's last give (t-17325): one that is
open for another reason (its agent's session ended, a time ran out) counts as given back, also at a step that waits for the decision. The run
keeps the number of the card's last report at each give for that, beside the stored run; a run from an earlier release has none, and any Return
the card shows counts there. With Review off nobody decides a report, so a card open again after its report is still read by the step.
One word is read once: when the way drawn for a decision, or for a card given back, leads back to the same step and nobody was given the
card since, the flow does not go round again. Accepted work is then done, a card the person put in To do since is taken anew, and any other
goes to Blocked with the leader told. The person's To do counts from the moment it is set, also when the run had read nothing before it: a run that
would end in Blocked for what was before ends instead, and the card is taken anew (t-17325). An agent that takes the card again by itself says something new with its next report or no (t-17325).

A **back edge** points at the step itself or an earlier one in `steps`, other than a `take`. An edge to a `take` step ends the task's run
and takes the next task; it is not a loop. Every other edge must point at a later step. A flow whose steps cannot all be reached from the
first one, or with an edge to a step that is not there, is refused.

## What branches may read

Only a `check`'s exit status or declared metric, and the board facts the writer itself committed. What an agent writes in a message, a
report or a task never chooses a branch: a report's text is passed on to the next agent as data, marked as the agent's (decision 3).

## What a reading refuses

`agora_core::flow::parse` refuses a flow whole, with a stable code, the step's id (empty for the document's own keys) and the key (an
edge's path, such as `if_false.exhausted`). Besides the tables above:

| Code | When |
|---|---|
| `too_large` | More than 64 KiB. |
| `not_text`, `not_toml` | Not UTF-8; not TOML. |
| `format` | `format` missing, not an integer, or not `1`. |
| `unknown_key` | A key the document, a step, an edge or a metric does not have. |
| `missing` | A key that is needed: `name`, `steps`, a step's `id` and `kind`, the keys of its kind, an edge table's `to`; `timeout` with `seconds` and `seconds` with `timeout`; `text` with `ask` `for = "go_on"`. |
| `invalid` | A value of the wrong type, range or word, among them: `slots` repeated; a `label` longer than 32 bytes; `seconds` outside 1 to 86 400; `given_back` on a `wait` not `for = "reported"`; `text` on `ask` `for = "review"`; a check's program empty, a word with NUL or longer than 4096 bytes; a `dir` with an empty part, `..`, a leading `/`, `\` or `:`; an `env` name starting with a digit or naming `PATH`, `HOME` or `SYSTEMROOT` (the clean environment's own), more than 32 of them, or a value not a string; a `metric` without `after` or without exactly one finite bound; a `note` empty or longer than 1024 bytes; `max` outside 1 to 10. |
| `duplicate_id` | Two steps with one `id`. |
| `unknown_step`, `unknown_slot` | An edge to a step that is not there; a `give` or `message` slot not in `slots`. |
| `edge` | `max` or `exhausted` on an edge that is not a back edge (an edge to a `take` is none); an `exhausted` edge that goes back; `tail` on an edge that does not leave a `branch`. |
| `branch` | A `check` whose `next` is not a `branch`, or a `branch` reached other than from a check's `next`. |
| `unreachable` | A step the first one never leads to. |

## How the window writes a flow

The window's visual editor (ADR-0169 phase (b), t-6175) writes a flow back as TOML in one canonical form (`apps/web/src/flows/flowWrite.ts`):
`format`, `name` and `slots` (left out when empty), then each step's `id` and `kind`, its own keys in the order of the tables above, then its
edges. A default the reading fills in is left out: a take's `todo` column, a check's `.` folder and 600-second limit. A loop's `max` is
written only when the flow gave one. An edge with nothing but its target is written as the target's id; any other is an inline table. Strings
are basic strings with every control character escaped. Within the 64 KiB limit,
writing a flow and reading it back gives the same flow, and so does writing it again. A compact document can grow beyond that limit in
canonical form. In that case the window warns before a visual edit and keeps Edit as text available with the original text.
Comments (`#`) are not part of the reading, so a visual edit drops them; Edit as text keeps the person's own text byte for byte. The
signature is over the bytes, so a rewritten text is a new version of the flow.

`schema/fixtures/flows/ok-written-NAME.toml` is what the writer makes of `ok-NAME.toml`, and agora-core reads it as the same flow: its
golden reading (`ok-written-NAME.json`) equals the original's.

## A machine's part

Each machine opts in with its own policy line `flow = off | give | give_and_check` (ADR-0169 decision 6, default `off`): `give` lets
a flow's gives reach this machine's agents, and `give_and_check` also runs its checks here. A value it does not understand, and a
policy file it cannot read, are `off`; the hub cannot set it. Before a flow's give or check reaches an agent, the machine checks the
owner's statement again itself: not expired by its own clock, `flow_sha256` the hash of the flow's bytes, and signed by one of the
owner's own devices it trusts and has not limited to projects (`approval.signature_invalid` `approval_id` `flow` otherwise).

On a board with Review, the person's Accept or Return of the work also decides the pending reports on the review tasks the flow
created for that work (t-6675). The same person and decision time appear on both cards, and the board stores both changes together.
Review tasks an agent created have their own decision.

## Enabling a flow on a node's board

For a project only this node writes (its own board, not shared through a hub), the node answers `FlowEnable` and `FlowStop` itself
(t-6003 S3b-2, `crates/agora-node/src/control/flow.rs`). It takes a statement only when all of these hold, and refuses with
`protocol.invalid_message` (`field` `project_id`, `statement` or `flow`) otherwise:

- it is for a project of this node, by its folded id, and the node's board writes that project;
- it makes the next team version (`team_version` is `expected_team_version` + 1); a team that moved on is `flow.stale_version`;
- its flow reads (the reading above), its `name` is the statement's, it starts with a `take`, it has no `ask for = "go_on"`, and it
  asks for no Review on a board without one, neither with an `ask` nor with a `wait` for `review_decided` (a board adopted for its team);
- it binds every slot of the flow and no other, and binds an agent only when it is one of the team's on this node;
- it moves no card to `doing` (there a card is Doing only by a give; see below);
- it is signed by one of the owner's own trusted devices ([A machine's part](#a-machines-part)).

The flow is kept with the team (in `local-task-boards.json`, whose version is then 5, so an older node sets the store aside rather than
drop a flow it cannot read) with what it has done since it was enabled: its state, its budget use and the task in hand. The answer is
`CommandOk.flow`, and the hub hears `FlowChanged` with the team's changes: `REPLACED` for a flow another one replaced, then `ENABLED`
with the statement. Enabling the very same flow again (at the next version) goes on with its task in hand; another one starts afresh.
A pending assignment and a running check follow the new statement’s end time, earlier or later. For a running check, the end is that of the statement this machine keeps now, nearer or later, by its own clock (t-15866). One it does not vouch for gives no more time, and the check's own limit stays.
Stop cancels an assignment still being delivered and ends an active check. Starting the same flow again does not revive either.
When choosing who gets a task, the flow skips agents whose plan limit is known to be spent.

`FlowStop` names the flow in force by its `flow_sha256`; it is written durably before it is answered, and the flow is no longer in
force (`flow.not_enabled` when it is not a flow in force). One that has spent its tasks is still in force and is stopped the same way:
its place and its cards are free for another flow. With `task_id` it stops one task's run instead (t-6653,
decision 7): that of the task in hand, or of the review task the flow made for it (`flow.not_enabled` when the flow holds no such run).
The flow stays enabled, the run ends and is written durably first, and both tasks are kept with the flow (at most 64, the oldest first
out) so its `take` passes over them, also after the same flow is enabled again, until the person puts the card in To do (t-15828: an edit
that names To do, also where it stands there, or a Done card reopened to it; a return from Review is not one; it clears the card in every flow of the board, in
the same write). An agent's call, a flow's own move and an edit of the title, the labels or the priority do not. Then the gives of that task not typed yet are taken back and a check out for it is ended.
On a shared project the Stop of one card is relayed as `FlowStop` with `task_id` to the machine holding that card (and its review task,
if any), only when that machine agreed `flow.stop_task.v1` (ADR-0169 Amendment H); the machine drops only untyped prompts for that card
and releases them with `FLOW_STOPPED`, leaving the flow enabled and any typed prompt with its agent. Older machines without
`flow.stop_task.v1` are sent nothing: to be sure there, stop the whole flow or take the card back from that agent.
A card already given stays with its agent, and the flow goes on with its next task. It checks no caller, because only the node's own control socket brings it. The Stop of a shared project's flow goes to the hub, and a
machine takes one of those only over its hub's link.

## Running a flow on a node's board

On a machine's own board the node's driver runs the flows enabled there (t-6003 S3b-3a, `crates/agora-node/src/mesh_server/flow_driver.rs`).
What a step does is decided by `agora_mesh::flow_drive::decide` (t-6269 S3d-2a), which the hub's runner of a shared board uses too; the
board's owner commits it under its own locks.
About once a second, and for each flow, it reads the flow and its run as the board committed them, takes the runner's next step and
writes the run with the card change that step makes in one durable commit; a notice goes out only after that. It reads facts from the
committed board, never from an event or from what an agent wrote, so a restart misses none: a run goes on from the step it stood at,
and a check that was out when the node stopped is lost and pauses its run (enabling the same flow again goes on with it), except that a person's Accept or Return already stored on the card is followed instead (on the hub's shared board, this recovery records no separate history line; the card shows the decision itself).
Before each step the node checks again, as for a give or a check ([A machine's part](#a-machines-part)): the owner's statement still
vouched for here (its device still trusted, by this machine's clock) and the machine's `flow` policy not `off`. Either failing pauses
the run in hand (refused, written once), and with no run in hand the flow takes nothing.

**On a machine's own board, Blocked is a card given back.** Its board has no Blocked state of its own (the window's Blocked shows a
card that waits on an unfinished dependency). So there (t-6003 Q9, which refines Q2), and on a shared board alike:

- `take` from `todo` picks an open card in To do (its stage) that waits on nothing and was not given back (no release reason), by the
  board's order (its place, then higher priority, then older); `take` from `blocked` picks an open card an agent gave back (with a reason, not the flow's own park). A review task is never taken.
- `move` to `todo` gives the card back open with no reason, in To do; `move` to `blocked`, and the Blocked of a used-up loop or of a card given
  back with nowhere set to go, give it back with the reason `blocked` (by `flow`) and tell the leader. A card the flow blocked is
  therefore not taken again by `take todo`, nor by `take blocked` (that takes the cards an agent gave back, never the flow's own park: t-7128, a flow that took from Blocked looped on a card the agent kept giving back); the person returns it, by moving it to To do, also when it stands there already (t-15815): that clears the reason, and the flow takes the card as a new one. A review card keeps its reviewer's reason. A person's take-back clears the reason too.
- `move` to `doing` is refused at enable: a card is Doing there only by a give.
- A `give` drawn after the person's Accept, before the next `take`, is refused at enable (t-17137): accepted work is done, and no board gives
  a done card. Setting up a flow names the step. A flow in force that has one stands as before: it pauses there (refused).
  Once stopped it cannot be enabled again, and a change of it cannot be signed, until that step is gone.
- A `move` that follows a `give` with nothing but a `message` in between is refused at enable (t-17325): it takes the card from the agent in the
  breath it was given in. Setting up a flow names the step; put a `wait` before it. A flow in force that has one goes on as drawn. Once
  stopped it cannot be enabled again, and a change of it cannot be signed, until that step is gone or waits.
- A card in Review or Done is the person's: a `move` of one pauses its run (refused). The Blocked of a used-up loop, or of a review nobody
  finished, leaves such a card where it is, tells the leader why and ends the run (t-15675).
- **A review its agent left** (its session ended, or the give never reached it: the review card is open again with no reason) goes to an agent
  of the slot again by itself, another one first, at most three times at one review step of a run; then its `given_back` way, by default the leader told (that nobody finished the review, or that a reviewer sent the work back: t-15894). An
  agent that gives a review back says why, and that takes the `given_back` way at once.
- **A card handed on** (an agent's handover, the leader's or the owner's transfer) to an agent the flow could have given it to at that step
  stays with its run, which now waits for the new one. Handed to anybody else it leaves the run: the run ends and the flow sends the leader a notice if reachable (t-15681).
  It is the same when the new agent reported the card before the flow looked (t-15843): a check never runs in the folder of an agent that
  neither holds nor reported the card. On a board two machines share, a card handed on is known to no machine as given by the flow, so its check
  is refused (`checkout`, ADR-0169 Amendment A decision 4) and the run pauses. Starting the flow again alone gives the same answer: the person accepts or returns the
  card and starts the flow again, or stops the flow for that card and moves it to To do.

- **What a person does to the card themselves** (t-17137), on both boards:
  - *Send to review*: no agent reported the work, and the person wants to look at it. So the flow asks nobody about it, no check and no
    reviewer: a check would run in the folder of an agent that reported nothing. The run goes to the next step ahead that waits for the
    person's decision, as for a decision made early, and says `sent_to_review` for the steps it left out. There an Accept takes `next`; a
    Return takes the `returned` way or, without one, ends the run with the card in the Backlog. With no such step ahead the run ends
    (`task_gone`) and the card stays in Review. A check already on its way sends the card back to nobody, whatever it answers. The agent
    that held the card hears it as it does a Take back: by a fixed notice on both boards (best effort on a shared board: a machine that is
    not connected gets none, and a flow's own take-back sends nothing).
  - *Mark done* ends the run, and so does deleting the card. The leader is told nothing.
  - A card the person opens again from Done while its check or its reviewer is out: put in the Backlog it is theirs and the run ends; put in
    To do it is read as one they returned.
  - *The flow's review card*: when the person takes it back from its reviewer, marks it done or deletes it, they look at the work themselves.
    No reviewer is asked again, the leader is told, and the run goes to the next step ahead that waits for the person's decision, or ends
    when there is none; the work stays in Review. The history says `review_withdrawn`. The board tells a take-back from a review its agent
    left by To do, which a flow's give sets on the review card with the claim (unseen while an agent holds it). So a review its agent left
    without a word stands in To do, not in the Backlog, until the flow gives it again; no flow takes a review card from there.
  - A change of the title, the text or the labels moves no run: a give not made yet carries the new text, and labels are read only by `take`.
    Nor does it start the wait at that give again: a window counts its ten minutes from the run's last step (t-18336).

**A flow that stands still says so** (t-15681, both boards, `crates/agora-mesh/src/flow_stand.rs`). A run paused for anything but the
owner's own Stop, a flow that has done all the tasks allowed, and a card the flow could give to nobody for ten minutes are told to the
project's leader, once for each cause. What was told is kept in memory: after a restart what still stands still is told once more. A notice
that reached nobody is tried again for an hour. On a shared board, owed notices are persisted in the hub's `settings` table in the step's
own transaction (t-17238): because a `MeshPost` carries no client id, delivery across a hub restart or standby takeover is **at-least-once**
(once too often with the same words is preferred over losing a notice). Each row carries a monotonic id that is never reused (even after
an empty queue, cap drops, or restarts). The persisted queue is hub-wide with a cap of 256 notices (oldest dropped first, counted in a log
line without notice text), expires entries after one hour, drops replaced or deleted flows only on start after their board is loaded (waiting
rows load their board automatically), and a standby hub can only restore rows already replicated via `settings` (an ACK whose cleanup has not
yet replicated may resend on takeover). The hub reads what the machine made of a shared flow's notice (t-15842): one it had
no room for, there or in the agent's inbox, is sent again a minute later, for the same hour; one without an answer is sent once more; one
for the leader goes to whoever leads then. A machine takes thirty posts a minute from all the hub's flows together, so what waits for one
reader goes as one post (t-16565): one post for a reader is on its way at a time, what comes meanwhile waits for its answer, and the next
post holds it all in the order it was written, of each flow's card the newest word only. A word that a flow stands still is left out when
the flow goes on again before it was sent. Notices still to be sent are kept in memory too: a hub restart loses them, while the card shows
how its run stands all the same. The same line of the log is written once, not at each pass. The flow keeps no other promise
to go on: a pause ends only when the owner enables the flow again. That gives a fresh number of tasks and steps, while the checks of the
last hour still count: a flow that paused for its checks goes on only once an hour has passed since them, and before that it pauses, and says
so, again. A card that lies open with no reason is given again.

**Seconds count while the machine is awake.** A `wait`'s `seconds` leave out the time the machine that keeps the board slept, and a clock that
was set (t-15681, `Awake`); the time it was off counts.

**A give** (t-6003 S3b-3b) is a leader's give (ADR-0155) made by the flow: the node checks the machine's `flow` policy (`give` or
`give_and_check`) and the owner's statement again, then gives the card to the first of the slot's agents of this machine (a role's
members in the team's order, those holding no card first, or the one agent bound) that runs now under that very identity, leaving out
an agent that acts without asking unless the statement names `include_skip_permissions`. It is counted against the give rates (one a
second per giver in a project, 30 a minute per project, shared with leaders) as `flow:<name>`, which is also the give's `by_user` in
`TaskDispatched`; flows of one name in two projects are two givers (t-15758). The card's claim and the run that records the give are one durable commit, so a restart never gives twice, and any
reason the card was given back with is cleared, and goes into the prompt as untrusted data (t-15894).
The hub keeps the reason with the claim until the holder reports, hands off or gives the card back, or the run lets the card go.
If the machine returns that exact claim because the prompt never went out, the next attempt at the same give carries the reason again,
even after a restart (t-18271). The person's Return note stays separate.
The prompt is the task's, then Agora's own line on what the flow does with the answer
(t-15894: after a report it goes on by itself; a review is passed with `task_complete` and sent back with `task_release`, so a reviewer that
cannot do it uses neither and tells the leader), then the note the last edge carried in a block of its own
(a check's output tail, from S3b-3c, in another, as untrusted data). Work a reviewer gave back carries the reviewer's reason too, in a
block of untrusted data that names the review task (t-15676). When all does not fit, the check's output goes first, then the reason, then the
note.

- No bound agent running now, the rates, or every one busy: the run waits and the give is tried again (the reason logged once). So does a
  review whose free agent did the work itself while another reviewer is busy (t-15712). A review its agent let go without a word goes to
  that same agent again only after 5, 10 and 20 seconds, on both boards.
- **An agent whose plan limit is nearly used is passed over** (t-15855), by the same rule as on a shared board (`agora_mesh::plan_limit::spent`):
  the newest reading of a window of its plan is critical or exhausted and that window has not reset. The machine goes by its own readings and needs no
  sharing turned on: ADR-0169 decision 7's "when the project shares its plan limits" rules what leaves a machine, and here nothing does. With one login of
  the agent's kind on the machine every reading of the kind counts; with several only what a status line of the agent's own account said, and
  an agent nothing is known of is given the card. When every other agent is at its limit the give waits, goes on by itself once a
  window has reset, and the leader on this machine is told once for the card under each enable (once more after a restart of the node).
  When the leader cannot be reached, the minute before another attempt counts time awake even if the clock changes.
- **The agent that holds the run's card, or its review, ends its session** (t-15779): on a machine's own board the card is open again at
  once. On a shared board the hub looks at each pass whether that agent still keeps its card, by what a board call reads, and settles the
  whole board as a call does, so a flow does not wait for somebody to call. An agent that is paused, or that its machine kept over a restart
  of its own, keeps its card. A machine that is not connected, or connected for less than 30 seconds, is not judged: it first sends what the hub
  missed. A board with no run under way is settled at the next call, as before.
- The policy, or only agents that act without asking: the run pauses (refused), as does a claim the board refuses (the card not open,
  waiting on another).
- A card open again with no reason after the flow gave it, still in To do (its prompt did not reach the agent, or its session ended), is read
  as given back: the `wait` takes its `given_back` edge, by default Blocked and the leader told. It is never given again by itself; the
  owner enabling a flow that stood still is the word for giving it again (t-15681).
- A card the person took back from its agent is theirs (t-17069): it is in the Backlog without the flow's mark, the run ends (`task_gone`),
  the flow takes its next card and the leader is told nothing. The board knows it by To do, which a person's take-back clears and a give
  that never arrived does not. Two exceptions. A flow that draws a `given_back` edge goes that whole way, `give` included, as signed; the
  card stays in To do when that way gives or moves it. When it does neither (a message only) and the flow was stopped meanwhile, the flow
  enabled again lets go of the card without that message. A flow that takes from the Blocked column has no such mark, so the card is read as
  given back, as above.
- **A restart before the prompt reaches the agent** (ADR-0169 Amendment I, t-17357). When a node starts with a prompt still in its
  queue, it gives the card back at the original claim. On a shared board the hub records the reason in the card's history. If the
  flow still holds that claim, it opens the card and puts the run back at the give in one commit. The same note and check output
  go with it. The flow chooses an available agent as usual, including for a review. A stop still stands.
  Each card gets up to three such retries in one run. Enabling the same flow again with the card still in hand keeps the count.
  A new run starts at zero. The fourth loss follows the usual `given_back` path. A refusal or a task an agent releases gets no such retry.
  A node or hub without `task.not_delivered.v1` keeps the previous behavior on a shared board.
- **A shared give its machine no longer allows** (t-16033) is not read that way, because the machine says so with the give-back
  (`dispatch_failure_reason` `FLOW_STOPPED`: its policy, the agent acting without asking, or the statement's device). While the flow is
  still in force, the hub writes one commit in which the card is open and the run stands at that give again, paused (refused), and tells the
  leader why. The owner enabling the flow gives the card again. A give of a review task goes to the next reviewer instead, as one left
  without a word does. A machine that says no reason is read as before.
  Said of a give claimed under an earlier start of the flow (t-18337; the word of a Stop that came late), it pauses nothing: the card is
  given again under the start in force, whose machine says no then if it still does. A claim stored by an earlier hub names no start and
  is read as before.
- **A give whose machine sees the flow's time end first** (t-16103; `EXPIRED`, or `FLOW_STOPPED` read past the end) is not read that way
  either, on both boards: the card is open and the run stands at that give again in one commit, not paused. Only the board's own writer
  ends the flow, at the end it keeps, with the card in hand: the leader hears that the time is over, and the flow started again gives the card
  again. So a machine whose clock is ahead, or that still keeps an earlier end, ends nothing: it refuses the next give before any claim, and
  the hub asks again after 5 s, 10 s and so on up to each minute. The leader hears once after ten minutes that nobody takes the card. A give in
  flight or put off does not hold the end back.
- **A shared give its agent cannot take** once the card is claimed (t-16122; `REFUSED`: its queue is full, or its terminal takes no prompt) is no
  agent's no either: the card is open and the run stands before that give again in one commit, not paused. The give's answer decides on
  from there. A full queue: another agent of the slot is asked, or this one after 5 s, 10 s and so on. No prompt taken at all: another agent, and
  with none the run is paused (refused). On a machine's own board such a card is read as given back; an agent with a full queue is
  not chosen there.
  When a person cancels a turn and throws the agent's queue away (`drop_queue`), the dropped card stays `UNSPECIFIED` on purpose so it stops
  for the person rather than going to the next agent at once; an agent that merely stopped or ended stays `REFUSED`.
  If a cancel catches a queued prompt after its last send check but before the adapter takes it, the node records it as waiting again
  while the cancel is unanswered. The next round also restores the record if the adapter started another turn and put the prompt
  back in the queue. Before it goes out, the prompt passes the send check again (t-18578).
  When the machine says so only after the run went on (the wait's time ran out, a message went out), nothing done since is undone (t-16148):
  back at the first wait the give is made again with the run's counts kept, and at a later wait the card is read as given back.
- Work that was sent back to a give stays sent back when that give is made again (F519188): the open card is not read as the person's Return,
  and the loop it came back along is not counted a second time.
- A give made again carries the note of the one that never reached its agent, also when the flow was enabled again or the hub started again
  in between (t-16992): it is read from the last edge that led to the give. When the work had also come back there along an edge without a
  note, nothing is said, since the run does not keep which of the two was the last.
- **On a machine's own board** a give taken back because its agent began to act without asking (t-16050) puts the run at that give again, in
  one commit with the open card: the flow gives it to another agent of the slot, or with none pauses there (refused) until the owner enables
  the flow again. When that happens right at the claim it is counted as a give lost to a restart is, and after the last one the card is
  read as given back. A give whose edge does more than lead on to the next step is read as given back too.
- **A card the person takes out of To do while the flow stands still** is theirs (t-16033): a run whose card came from To do lets go of it when
  the flow is enabled again, and takes the next one. So is one taken out while it waits open for its give (t-16103): the run ends
  (`task_gone`), and a claim already on its way is refused.
- **A shared give is recorded before the card is claimed** (t-15678), since a check runs only for the agent recorded. When the record
  cannot be written nothing is claimed or typed, and the hub gives the card again 5 seconds later (`board.not_saved`).
  The record goes only when the hub refused the claim or answered that it took the card back at that claim; no answer leaves it.
- **A claim whose answer does not reach the machine** (t-18337: the link was cut, or the hub took longer than 10 seconds) may be stored
  all the same. The machine types nothing and refuses the give (`board.unavailable`). It gives the claim back as `REFUSED`: at its revision
  when the answer comes late, otherwise by the SHA-256 of the give's reference (`dispatch_digest` of `task_dispatch_release`,
  `protocol.md`) once that call has ended and a link is up, also after a restart. While the hub does not find the claim, it is
  asked again for ten minutes at least. The hub does the same itself when the refusal reaches it. Either way the card is open and the run
  stands at that give again, as for a give its agent cannot take. It happens only while that very claim holds the card: a report, a
  hand-over, a Take back or a new claim since stays. A give without any answer from the machine opens nothing, as its prompt may have
  gone out.
  The hub keeps the same guarded claim identity for a late legacy claim whose full-length reference was forgotten or whose leader's
  grant no longer holds (t-18985), independently of the flow's delivery and without creating dispatch provenance. A card the flow
  stopped or replaced can therefore be released once its machine confirms that it never received the claim's answer. A legacy give with
  no reference is not covered; the follow-ups keep it.
  A node that ends while it waits for the claim's answer gives that claim back at its next start (t-19468): right before it asks it
  writes the give's digest to `untyped-gives.json`. When the answer is here, one write puts the prompt's own row in its place, or none
  for a prompt that leaves at once, and only then may the prompt go. If that row can be taken off the disk in no way, the prompt is not
  sent and the card goes back (`board.not_saved`). A disk that took no row before the question holds no prompt back.
  An older machine with a newer hub: the card goes back when the refusal arrives, and stays claimed when the link was cut. A newer machine
  with an older hub: the card goes back when the claim's answer comes late, and otherwise stays claimed.
- **A node that stops lets a prompt being typed finish**, for at most half a second (t-15678). One its agent does not read is cut off
  then: the node's log says so, and its next start gives the card back (t-15701).
- **A machine's board handed to the hub** (t-15709): before the board is frozen, every give on it that has not reached its agent is taken
  back. A flow's give stands at that give again, uncounted, so a refused hand-over gives the card once more (the flow does not go along
  to the hub); every other card goes open, and for a person's give the leader is told. While a give on the machine is between its claim
  and its prompt, including a terminal paste waiting for its first write, the hand-over is refused and the hub asks again.
  Once the hub has accepted the board, the flow's checks running here end.
- **A prompt that waits for a terminal agent also waits while that agent is to wrap up for a pause** (ADR-0210), within the 15 minutes a
  held prompt has.
- **A give that waits for its agent's turn is asked again right before it is typed** (t-15678), and once after its claim: the machine's
  `flow` policy, the owner's statement and the device that signed it, the flow in force and, on a machine's own board, its run still
  giving this card to this agent. If the give no longer stands, nothing is typed and the card goes back open.
  On both local and shared boards, Stop can withdraw a card's terminal paste after it leaves the held slot, up to the point
  where the input writer starts its first write. A shared project's give is held to the same
  policy and statement on the machine it waits on. The policy counts as off once it has read so for 5 seconds: until then no step
  runs, nothing is typed, a give in a structured agent's queue is held there, and nothing is paused or taken back.
  An agent that began to act without asking meanwhile gets nothing either, unless the statement includes such agents; the same holds for a
  leader's give and its grant, whose version and expiry are also read once more right after the claim (t-15769).
- **A give after the task was reported gives a review task** (t-6003 Q7(a), ADR-0155): the flow makes one for it, titled as the
  task, linked to it (`reviews`) and created by `flow`, written in one commit with the run that names it, then gives it as above. Its
  prompt says which task it reviews, that the work is done and not to be done again, and the reviewer's two answers: `task_complete`
  passes the work, whatever its summary says (no step reads an agent's words); `task_release` with a reason sends it back along the
  `wait`'s `given_back` edge, by default to Blocked. The give that returns the work closes the refused review task in the
  same commit. It appears under Done on a machine's own board and is archived on a shared board. Both keep its reason.
  The next report gets a review task of its own (t-15676). On a shared board the hub's answer to the claim names the reviewed task (`flow_reviews`), the refused review (`flow_review_task`) and its reason
  (`flow_review_note`), and why the card itself was given back before (`flow_given_back`, t-15894); an older hub sends none, and the prompt then lacks only that. A refused claim closes no review. A review card a
  person or an agent made by hand is given with its own words only. An agent that held the task never takes it: the slot's other agents come first, and with only
  such agents bound the run pauses (refused), the review task left open. A restart gives the review task the run made, never a
  second; one still open and given back by no one is given again at the next give of that step. The `wait` after it reads the review
  task's report. On a machine's board without Review, a back edge can reopen the reported task and give it again if that
  task was last assigned by this run (t-6674). The board commits the reopen, claim and run together and records a REOPENED line
  for the flow.
- With Review on, a report waits for the person, and a back edge takes it back only after a no to that very report (ADR-0169 Amendment F,
  t-15780): a check of the flow that failed, or the agent that held the review card this run made gave it back with a reason. A check that was
  refused or lost, a reviewer whose session ended, a reminder and time running out are no such no. A card handed on inside its slot, or on and
  back, before the flow looked goes back like any other: the run takes the newest claim (t-17882). A run kept by an older version may name
  no claim: then the flow takes none for its own, and without Review such a reported card is not taken back. In the commit of the give the board looks
  again: the report still waits for the person, it has the number the run went on from, and nothing outside the card waits for it (it is no
  subtask's, and no GitHub draft made from it waits for the owner); on a shared board the report's assignment is the run's claim too. If one
  of these does not hold, the card stays in Review and the run pauses at the give, refused, and the leader is told. The report is closed as
  returned by `flow:<name>`, never with a person's name, and reads nowhere as the person's Return; the review card made for it is closed with
  it. A press on the old report (Accept or Return) is then refused, `task.review_stale`; one that came first stands, and the flow reads it.
  A card another agent started on that report keeps its agent and shows that it waits again. Once the loop's `max` is used up, the last
  report stays with the person.
- The number of the report, and whether it got a no, is kept beside the stored run, since an earlier release refuses a run with a field it does
  not know: a machine's own board in the file `local-task-board-reports.json`, a shared board in the flow's entry (`report`). The file gets
  the words a commit brings before the store does, beside the ones it held, so a node that stops between the two writes keeps the word of the
  store that is left, and a person's Return of a report that got a no still goes the Return's way (t-18489). Where it is missing
  the card is not taken back. On a shared board the agent's machine must be new enough too: an earlier release refuses to claim a card in
  Review (`task.not_open`). Another agent of the slot is asked then; with none left the run pauses at the give, refused, as before, and the leader is
  told that this machine may run an earlier version.
- A review that stays with its agent for two hours without a report is told to the project's leader once, with the reviewer and both tasks
  (t-15895). Nothing is taken away and the run waits on. The time this machine sleeps does not count, nor, on a shared board, the time the
  hub's own machine sleeps or the reviewer's machine is not connected (that last count starts again with the hub). That it was told is
  kept in the run, as a loop count on the `wait` under a key no `wait` has an edge for, so a restart does not tell it again and an
  earlier release reads the run.
- Stop, another flow in its place and the expiry take back the gives not typed yet (a prompt held for its agent or still queued), and
  give their cards back open; one already typed stays with its agent, as a leader's (ADR-0169 decision 7). The same flow started again
  (t-15866): a give that waits goes by the statement in force now, its end, nearer or later, and whether it includes agents that act
  without asking. What a Stop ended stays ended, also when the flow is in force again before the machine looked.

**A check** (t-6003 S3b-3c) runs on this machine ([How a node runs a check](#how-a-node-runs-a-check)) in the checkout of the agent the
run last gave its card to: the task's, or its review task's. That agent holds the card or reported it with no decision yet; a check
of a finished or open card is refused (`checkout`). The check sees that checkout as it is when it runs: work the agent went on with
there since its report is part of it (agent-224). The run is written as having sent the check, under a fresh `run_id`, before the
check leaves, so a restart never sends it twice: a check out when the node stopped pauses its run (lost), unless the card already holds
the person's Accept or Return, which the run then follows (t-18437).
So does one that got no answer five minutes after its own time limit, the time its machine slept left out (t-15712). No check starts while
its machine, project or agent is being paused (ADR-0210): the run waits. On a shared board the agent's machine answers the request with
`agent.pausing`; that, and a check of that agent already running there (`busy`), is "not now": the request leaves the hour's count, and
the hub asks again after 30 seconds (t-15712). `flow.stale_version` and `flow.not_enabled` mean that the machine does not have the flow yet as
its owner just started it (the hub sends the team first, then the flow): "not now" too, asked again after 1 second, then twice as long
each time up to 30 seconds. A machine that still does not have it after five minutes (it may not trust the device the flow was started
on) pauses the run (refused), and the leader is told that once (t-15829). The answer comes back on the
check's own thread and the next step takes it, only for the check the run waits on, once: its outcome picks the `branch`'s way, and
an edge with `tail = true` keeps the output tail for the next give's prompt. If the board write fails, the next pass tries the same
answer again only if the run still waits for it, without running the check again. If the person has already accepted or returned
the work, that decision takes precedence over a lost check, a missing checkout or a timeout. Otherwise a refusal or timeout
(`flow.policy_off`, `flow.check_refused`, `flow.check_timeout`, `flow.budget_spent`) pauses the run (refused, t-6003 Q5) at the check's step, so
enabling the same flow again sends the check again (t-6269); the code is in the node's log. Stop, another flow in its place, the expiry and a run paused or ended otherwise end the check still running, and its
answer is dropped (ADR-0169 decision 7); the same flow enabled again sends the check again, with a new id (t-6451).

A `message` reaches this machine's agents only: the project's leader, or the agents bound to a slot, as a notice of kind `flow`
(`[flow <name>] <text> (task <id>)`, t-15894). A message to the person has no inbox on a machine's own board yet: the node's log keeps it.
On a machine's own board the node keeps up to 256 notices awaiting delivery, newest first when space runs out. The original
notice file is staged before the step commits. A second file records the IDs of committed notices so a later step does not
invalidate them. If the node stops between those writes, the saved board identifies the committed step at the next start,
even when another card is still in hand. A step that did not commit sends nothing. An older node reads only the original
file and may discard a notice after the flow advances. While either file is unreadable, new notices wait in memory and
can be lost if the node stops before it can save them. Each step is a
line in the node's log (the task, the step and what was done); the board's audit is `FlowChanged`, and the card in hand (and its review
task) shows its run as `LocalTaskBoardRow.flow_run` (S3b-3c): the flow, the step, its loops, the last note and whether it runs, waits or
is paused. The output of the check that sent the work back stays under that note until the agent reports the work again, though the give
already took it along (t-15780). Each step it took on a card is also that card's history, as the hub records it below (t-6661): kind `FLOW_STEP`, the agent
`flow:<name>`, the text `<step> · <why> · went back <n>` (`agora_mesh::flow_drive::Taken::history_text`, one text for both), recorded
with the run that took the step and kept in a file beside the board's store (`local-task-board-history.json`), never in the store: a node
before this release reads the store as it always did, so going back to it needs no backup and refuses nothing. The file is written right
after the store's commit, best effort (history is advisory): a crash in between, or a failed write, loses lines and never doubles or
invents one; a line this release would not have written is dropped when the file is read, never the board. A window's `TaskRead` of the
card carries them, oldest first, at most 32 a card and 4096 in all, and they go with their card. The person who enabled the flow is not
named: the node knows the signing device, not the person. The owner's Stop of one task's run (`FlowStop.task_id`) writes its `stopped` line here too.
When an agent stops with a flow's prompt still in its queue, the local board records a `not_delivered` step at the give when
it opens the card again (t-18156). This history entry leaves the run and its budget unchanged. Cancelling the queue deliberately
writes no such entry.
One line there is no flow's: a card a restart opened again before its agent was told of it reads as the hub's own entry, kind
`DISPATCH_FAILED` with the reason `NOT_DELIVERED` and the agent (t-17734). An earlier release shows that line as a step that did not
reach the agent.
New local `give` lines also name their actual recipient through the existing `TaskHistoryEntry.assignee_agent_id` (qualified as
`node/agent`). This is captured with that give, never inferred from the card's later holder. The old history file's strict shape is
unchanged: `local-task-board-history-agents.json` keeps this advisory information separately, joined to positions in the exact
history snapshot. Both files keep the same retained cards and line limits. An older release ignores the additional file and can
still read and write the board and its history; a missing, corrupt, inaccessible or mismatched additional file omits recipient names
only. Board-only changes keep names while the history bytes remain identical; a changed history snapshot invalidates earlier metadata.
The recipient file is written only when its content changes, and failed writes are retried at the next commit. A crash or failed write
can lose names. Earlier lines without recorded recipients stay unnamed.
A paused run's card also says why, as one word (`TaskFlowRun.paused_why`, Amendment E): what stopped the whole flow first, then what the
run waits for. A run that waits as refused says what is known of it: for a check its machine refused the machine's reason (`confinement`,
`checkout`, `start`) or `timeout` when it ran past its time; `untaken` when a check's machine never took the flow; `not_allowed` when the
agent's machine no longer lets the flow give it work; `earlier` when that machine did not take work back from Review, most likely as it runs an
earlier release. A machine's answer carries only the first three words; the others are the board's own. The leader is told the same cause.
A window that does not know a word says only that the flow paused. That reason alone is not part of the stored run, which an older release would refuse: a node keeps it in `local-task-board-pauses.json` beside the board's store,
bound to that one pause, and a hub beside the run in the stored board. Where it is missing the word is `refused`.

## The hub's runner of a shared project

ADR-0169 Amendment A, S3d-2b (`crates/agora-hub/src/hub/flows.rs`). Every second the serving hub takes the next steps of each shared
project's enabled flow with the same decision as a machine's driver (`agora_mesh::flow_drive::decide`), its team's agents on any
machine. Each step is stored with the card change it makes in one `store_board`: the flow's run (its state, budget use, the task in
hand and its run) is kept with the stored board beside the owner's statement and who enabled it, so a restart goes on from the last
stored step, and a store that fails puts the board and the run back together. Before each step the person who enabled the flow must
still have the signing device on the hub (revoked: the run in hand waits for the owner, refused; with none in hand the flow is
stopped, and the project's leader is told why). A run that asks for a Review on a board that has none any more waits for the owner too,
refused; turning Review off under such a flow is refused `flow.needs_review`. Each step it took on a task is that
task's history, kind `FLOW_STEP` (decision 5): the actor is the person who enabled it and the agent `flow:<name>`, the text
`<step> · <why> · went back <n>`, why being the board fact it read (`open`, `reported`, `given_back`, `review_accepted`, …), the action
(`taken`, `moved`, `messaged`, `blocked`) or how the run ended (`next`, `returned`, `task_gone`, …). A spent budget or the expiry is
recorded as `FlowChanged` with no person, and the machines are told it as a stop. A `message` goes to the team's agent on its machine
as a mesh post from `flow` (`[flow <name>] <text>`), best effort; one to the person is kept in the hub's log. When a back edge
returns to a give on a shared board, the hub compares the report's assignment with the run's claim, with Review on the report's number
too (above), and reopens the card in the same commit as the receiving machine's claim. The machine carries the signed edge note and labels the
check tail as untrusted output. The hub records REOPENED for the flow in that commit, and no RETURNED line, which is a person's.

A give (S3d-3b) goes to the first agent bound to the step's slot (a role's members in the team's order, those holding no card on the
shared board first, t-6624) that runs now, under that identity, on a machine that agreed on
`flow.shared.v1` (none: the give waits, said once in the log), as a `TaskDispatch` with `flow_give` (the flow's hash, the slot, the
team version) and a reference bound to the run as stored and to the run with the give in it. The machine checks it against the
owner's statement it keeps (S3d-3a, `docs/specs/protocol.md` "A shared project's flow"), never against the hub's word, and claims the
card with that reference: the claim goes on only while the flow is the one enabled and its run the one given from
(`flow.not_enabled` otherwise, and nothing moves), and it stores the run with the give in it (`give · given`) in its own transaction.
An agent whose route's plan limit is spent in the project's plan-limit view (the newest reading of any of its windows is critical or
exhausted and that window has not reset, however long ago it was read, t-15867) is passed over; when every agent the give could go to is, the give waits and the project's leader is told once in the flow's post.
Until the machine answers, or the reference ends after two minutes, the flow gives nothing more. A machine that refuses it is passed
over while another agent of the slot has not refused; once every one that runs has, the run pauses, refused, written once. Of the agents
asked equally often, one that is neither in a turn nor waiting for the person is asked first, by the state the hub shows; one whose state
is not known counts as free (t-15962). A free one whose machine cannot take it yet is asked once more, after 5 s, before one in a turn is.
When every one is in a turn the card is given all the same: its machine takes it and the prompt
waits there behind the turn. When a machine cannot take it yet (another prompt already waits for the agent, the agent gone, the machine
behind on the team or the flow, no answer), the agent of the slot asked least often is asked at once, and the same one again after 5 s, then after 10 s, 20 s, 40 s and each minute. The hub keeps this in memory: after a restart each is asked afresh. A hub restart forgets a give in flight with its reference; while the flow is about to give a card, it is claimed
only through that give (S3b-3: the machine's claim with the lost reference, or an agent's own, is refused `flow.not_enabled`, and
automatic pickup leaves it out, t-6451), so the runner gives it again. The same holds, on a machine's own board too, for a card the flow gave that is open again (given back, returned, taken back, its agent ended),
whatever step the run stands at, until the run's next pass moves it (t-15921, t-17708), or until the check that is out for the card is
answered; the owner who wants to give it to somebody else in that time uses Stop for this task first. Free to claim stay: a card
a run waits for without having given it, any card of a stopped or paused flow, and one the run
lets lie because an open card is no new word there: work already sent back once that is open again while its reviewer has the review, or
that the person returned at a `wait` for a give-back with a time. The note of the edge that led to the give (and the check's tail, where
that edge keeps it) comes back in the hub's answer to the machine's claim, for every give (t-10570, as a reopened card's did since
t-6674): the machine puts the note into the prompt only if it is one of the owner's signed edge notes of the flow in force, and the tail only
if such an edge asks for one, as untrusted output; `TaskDispatch` itself carries neither.

A check (S3d-4b) is stored as sent, with the steps the run took to it, and then goes as `FlowCheckRun` to the machine of the agent the
run gave its task to, only one that agreed on `flow.shared.v1` (none: the check waits, said once in the log). That machine runs it only
for the agent it recorded giving the task to, under the flow it keeps (S3d-4a). The owner enabling the same flow again keeps that record
(t-15822): it counts while the new statement and the team bind that very agent on the machine. Which run of it may
hold a pinned flow's check is judged by the owner's statement in force, at the check's start and while it runs (an
agent it names without a pin may hold it on any run), so fresh pins confirm an
agent that was restarted (ADR-0185, t-15835). A Stop or the end date drops it, and so does the end of the agent's hold on the card: the agent
gave it back, the owner took it back, or it was handed on (t-17708), unless the flow draws a check on the way of a card given back. Its result, taken once and only for that check, moves
the run along the check's branch with the history entry `<check> · passed` or `failed`; a decision already made by the person takes
precedence over a lost check, a missing checkout or a timeout, as on a machine's own board. Otherwise a refusal pauses the run
at the check's step, so the owner enabling the flow again sends it again. No answer
by the check's own time and a minute more, a link gone, or a hub restart with the check out pauses it as lost, unless the person had
already accepted or returned the work, which the run then follows (t-18437): it is never sent again
by itself, and the owner enabling the flow again resumes it. An answer the hub's store does not take (a full disk) is kept in memory
and taken again every second. A check no run waits on any more (a pause, a Stop, another flow in its
place, a lost answer) is ended on its machine when that machine agreed `flow.check_end.v1` (ADR-0191); on an older one it runs to its
end, its answer dropped. A shared card shows its run as a machine's card does: the hub states it
with each change of the card it stores (`TaskChanged.flow_run`), and again, the card otherwise as it stands, when only the run moved
(a give answered, a check sent, a pause), a restatement that moves no claim revision, so the holder's checkpoint stays.
The owner's Stop of one task's run (`FlowStop.task_id`, t-6653) ends it here as on a machine's board: the run ends, the history entry
is `<step> · stopped · went back <n>` on the task (and the review task the flow made for it), and `take` passes over both
until the person puts the card in To do (t-15828).
The machines are not told, because a node of today reads a relayed `FlowStop` as the whole flow's (Amendment A decision 1): a give
already on its way is refused at its claim (its run is gone), one already claimed stays with its agent, and a check out for the task
is ended on its machine when it agreed `flow.check_end.v1` (ADR-0191, which names only that check), else runs to its end there, its
answer dropped.

**When a board is loaded** (t-15684; a hub's start, a takeover), its flows are put right before their first step, and what changed is
stored: a check lost with the restart is shown on its card (or the run follows the person's decision the card already holds), and a run that cannot be read stops its flow. The stored board says the
number of the hub's last event it was stored with. A standby copy gets the hub's events as they are stored, and the boards with the
next round of its tables, about 5 s later at most; so a hub taken over from it may know of a claim that its board does not show. When a
card's last change, or a card's place in a flow, is later in the log than on the board, each enabled flow of the project stops for its
owner before it gives or checks anything. The flow keeps its cards, takes no new ones even with a free slot, and the
leader is told. A flow the log shows stopped stays stopped. A board without that number (stored by an older hub) is not compared. Not
covered: a claim of the last moment before the hub was lost (about 50 ms), which neither half of the copy knows.

**A card the log knows more of** (t-18379): at each load the hub reads every card of the board as it was stored, before the claims of
ended runs are given back, beside the hub's own row of it in the log. A card whose holder, done mark, review (its revision and state) or
archive mark differs (claimed, reported, decided, archived or released after the copy) is held behind, in memory only, so it is found
again at every load until a person decides it; a store of the board does not hide it. One the log shows given back (open, held by
nobody, not archived, with no report on it) takes the log's word at once. Nobody claims a card held behind, no flow takes it and no pickup rule gives it. Until
then whom the log shows holding one by a claim has work in hand for every flow, and whom only the old copy shows on it has not (t-18548).
The room an archive needs is never made by removing one. Every agent's call
naming it is refused, its holder's too (until a person acts it cannot report it), with `task.not_open` (a claim) or `task.not_owner`
(any other call) and `reason` `behind`, a `task_checkpoint` too.
Nothing of the card is said from the board, whenever the change was made (a claim the load gave back as its run ended, too), so the log's
word stands. A flow's run whose card or review card is held pauses once, refused, before it does anything else, and the leader is told which
card; a review card of held work is claimed by nobody either. A person who decides the card (a
Take back, a Mark done or Send to review, a Reopen, an archive, a review decision) makes it take the log's word first: its holder,
state, review and archive mark become the log's, in memory, the step is checked against that as any step and stored with it, and a
refused or empty step puts the board back, so the card stays held. Every agent the log's history of the card names (its holder, its
reporter, those it was given to) becomes one of its holders, so none of them reviews it; a history cut short makes them unknown. A report the log keeps but the board does not comes with an empty
summary (the log keeps no words of it). A Take back needs the claim the log shows; the window reads that claim's revision. An edit of
the card's text or place, and a hand-on, are refused until it is decided. The leader's notice of the stopped flow names the cards and
the presses that free them. With no flow enabled, the leader gets the same list on takeover. If the team has no leader,
the hub only logs the held cards. Storing the board records the current event number, so another start does not repeat the notice
for cards still held. Not covered: a card made after the copy (its
number is kept, t-15811), one edited or moved after it, and a card that only an older hub wrote.

Loading the older board leaves the logged claim revision and the holder's checkpoint intact. A refused Take back keeps both.
A successful Take back ends the claim and clears its checkpoint, as on any shared board.

## How a node runs a check

Build step 4 (t-6004), in `crates/agora-node/src/flow_checks.rs`. S4a, built: how the check runs once the node took the request. S4b:
the request itself (`FlowChecks`, built) and the node's own service, built (S4b-2a): the mesh keeps it for the driver of a machine's
own board, which starts its checks (S3b-3c, [A check](#running-a-flow-on-a-nodes-board)), and the node offers `flow.check.v1` under
`give_and_check`; the hub's `FlowCheckRun` comes with shared projects' flows (S3d). Threat model T136.

- **Taking the request.** In this order, each refusal at once and before anything runs: the machine's `flow` policy is
  `give_and_check` (`flow.policy_off` `policy`); a `run_id` of 16 bytes, a `flow_sha256` of 32 and a statement
  (`protocol.invalid_message`); a flow in force for the project on this machine (`flow.not_enabled`) that is exactly the statement the
  request carries (`flow.stale_version`); not past its end by this machine's clock (`flow.check_refused` `expired`); its `flow` hashing
  to its version and the owner's device still trusted for it, with no issue window since the node kept it while fresh (`signature`); a
  `check` step `step_id` in its TOML (`step`); `agent_id` a running agent of the project here holding `task_id` or having reported it
  (`checkout`); no check of that agent running (`busy`); fewer of the project's checks in the last hour than the statement's
  `checks_per_hour` (20 when unset, 120 at most) by this machine's own count (`flow.budget_spent` `limit` `checks`); and the `run_id`
  not taken before (`replayed`), spent only when all the rest passed. A refused request starts nothing and counts for nothing.
- **Whose.** The task's holder as this machine's own board records it (the agent holding it, or that reported it with no decision
  yet), a running agent of the project here. On a board without Review the report finishes the task at once; while the run's check of it is
  out, the holder is then the agent the run gave it to, when that agent's own report under the run's own claim finished it (t-15960). A
  finished task opened or claimed again since, put away, or of a paused or stopped run has none. Its check gets the
  narrower of the confinement its current launch was recorded with and the machine's setting now, which must be the same level:
  unconfined only for an agent launched unconfined on a machine that does not confine now, the profile its kind gets in that checkout
  for a confined one (never wider than the agent's), and `confinement` when the launch's level is not known or is not the machine's
  level now (either way). For a run taken up from the holder after the node started again, the level is the one the node's session
  ledger names for that very run (Amendment E), unless that run ended or its stop was asked for. All of this is
  judged once more right before the check starts, and the check starts with that answer; another run by then, or one the machine
  cannot identify, is `confinement` too.
- **Run ids** are kept until the statement's end in a store of their own, across a restart (at most 16,384; full: `node.resource_limit`).
- **The node's stop** ends its running checks; they answer nothing.

- **Where.** `dir` below the task holder's checkout, with every link resolved, and still inside the checkout: a folder outside it, one
  reached through a link that leads out, or one that is not there is refused (`flow.check_refused` `reason` `checkout`).
- **What.** The `argv` alone, never through a shell. The program is found on the clean `PATH`; one that cannot be started is refused
  (`start`).
- **Environment.** Cleared, then `PATH` and `HOME` as the node has them, what the system itself needs (on Windows `SystemRoot`),
  on Windows the node's own values of `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, `TEMP`, `TMP`, `PATHEXT`, `COMSPEC`, `CARGO_HOME`,
  `RUSTUP_HOME`, `SystemDrive`, `windir` and the program folders (`cargo`, `rustup` and MSVC need them; never the agent's or the flow's
  values), and the flow's `env`. No input.
- **Programs on Windows.** A check names a program that exists on its machine, as that machine finds it. The program is looked up in the
  clean `PATH` in order, and with the usual `PATH` a bare `bash` is the system folder's `bash.exe`, the WSL launcher: `["bash",
  "scripts/check-docs.sh"]` then runs the script inside a Linux distribution (`/mnt/d/...` paths, Linux tools, none of the Windows
  ones), not in the checkout's own environment. Measured on WHITE, started as the node starts a check (2026-12-14): `["cargo", "fmt",
  "--all", "--check"]` (exit 1 on a diff), `["git", "diff", "--check"]` (exit 2 on trailing white space), `["powershell", "-NoProfile",
  "-Command", "..."]`, `["pwsh", "-NoProfile", "-Command", "..."]`, and Git Bash by its full path, `['C:\Program Files\Git\bin\bash.exe',
  "scripts/check-docs.sh"]` (a TOML literal string keeps the backslashes; use `bin`, not `usr\bin`, whose bash finds no `uname` or other
  tools under a cleared `PATH`). A bare `bash` is Git's only when Git's `bin` or `usr\bin` comes before the system folder in the node's
  `PATH` (measured: first, yes; last, no), which a flow cannot count on across machines.
- **Confinement.** When the task holder runs confined (ADR-0047), the check runs under the same confinement. Where this machine cannot
  put it on a command the check does not run (`confinement`): never unconfined in its place. On Windows this is every confined agent's
  check in phase (a), since there the confinement is put on an agent's terminal only.
- **Time.** At most `timeout_s`. Past it the check ends and its output is dropped (`flow.check_timeout`, `limit_s`).
  Long-lived helpers started by the check, such as build servers, also shut down with it.
  On exit, timeout or Stop the node ends the process group on Unix or the job on Windows. On Linux the check runs in a scope of its
  own where the user's service manager gives one, and all that is left in that scope ends too, whatever session or parent it has. What
  the check asks another service to start (`systemd-run`, a container) is not in it and goes on. On macOS, and on Linux without such a
  scope (a server without a user bus, and it may be so for the first check after the node started), the node instead tracks up to 256
  descendants, first after half a second and then every two seconds, with a final look at exit, timeout or Stop. A child
  in another session can still be ended if the node observed its ancestry and can verify its identity again. A child that
  leaves the group and is reparented before it is observed can survive. The node leaves uncertain identities alone.
- **Output.** All of it is read, so a full pipe never holds the check, and its last 64 KiB are kept. The metric is read from them (the
  number after the last `after` text: an optional sign, digits and an optional fraction, after spaces or tabs). The tail is their last
  4 KiB: the node's known secret values are replaced first, over the 64 KiB (so a secret cut in half at the edge never shows), then
  control characters are dropped but newlines and tabs, and the cut falls on a character. The tail is untrusted text.
- **Outcome.** Exit status 0, or with a `metric` the number within its bound (no number is false). `exit_status` is the exit code, or
  minus the signal that ended the check.
- **Stop.** A check of a flow that is stopped, replaced or expired is ended at once and answers nothing. When the same flow is started
  again while its check runs, the end is that of the statement this machine keeps now, nearer or later, by its own clock (t-15866). One it
  does not vouch for gives no more time, and the check's own limit stays.
- **This machine's word** (t-15678). A running check is ended when this machine's `flow` policy no longer is `give_and_check` (off counts
  once it has read so for 5 seconds), on a machine's own board and on a shared one, and answers `flow.policy_off`: the run pauses. It is
  also ended at the flow's end by this machine's own clock, with or without the hub.

## The template

One template ships per preset. `lead-dev-review`:

```toml
format = 1
name = "lead-dev-review"
slots = ["developer", "reviewer"]

[[steps]]
id = "take"
kind = "take"
column = "todo"
next = "give-developer"

[[steps]]
id = "give-developer"
kind = "give"
slot = "developer"
next = "wait-developer"

[[steps]]
id = "wait-developer"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "tests"
kind = "check"
argv = ["cargo", "test"]
timeout_s = 600
next = "tests-passed"

[[steps]]
id = "tests-passed"
kind = "branch"
if_true = "give-reviewer"
if_false = { to = "give-developer", note = "The tests failed. Their output is below.", tail = true, max = 3 }

[[steps]]
id = "give-reviewer"
kind = "give"
slot = "reviewer"
next = "wait-reviewer"

[[steps]]
id = "wait-reviewer"
kind = "wait"
for = "reported"
next = "review"

[[steps]]
id = "review"
kind = "ask"
for = "review"
next = "tell-leader"

[[steps]]
id = "tell-leader"
kind = "message"
to = "leader"
text = "A task passed its review."
next = "take"
```

The person changes the check's `argv` for the project (for example `["npm", "test"]`) before enabling it; the window shows the parsed
graph and the exact command before the owner signs.

The set-up window's copy of this template adds `label = "flow"` to the `take` step, so a flow it sets up takes only the To do cards
labelled `flow` (a step without `label` takes any card, and the window warns about it). The block above stays as the signed fixture's
bytes, byte for byte.

## The templates Set up a flow offers

t-11010: Set up a flow starts from one of these files in `manifests/flows/`, shown as cards with a small drawing of their steps; the
dialog opens with the first. The window imports each file byte for byte (`apps/web/src/flows/flowTemplate.ts`), and
`crates/agora-node/tests/flow_templates.rs` reads the same files: each must parse with the shared reading, be runnable on a board with
Review (the hub's and a machine's own), be named as its file, and take only cards labelled `flow`. A template is a starting point: the
window fills in a new draft's notes and messages in the window's language. Pasted and existing flows keep their own text.
The person can edit the messages and checks before enabling the flow. The owner signs the text the dialog then holds.
On a To do card, the details explain a missing label when all known flows taking from To do require labels and none match.

| File | Slots | Steps |
|---|---|---|
| `lead-dev-review` | developer, reviewer | The template above, with `label = "flow"` and the `returned` way below. |
| `dev-review` | developer, reviewer | Take → give the developer → wait for the report → give the reviewer → wait → Review → tell the leader. No check. |
| `dev-tests` | developer | Take → give the developer → wait → check `cargo test` → passed: Review → tell the leader; failed: back to the developer with the output, at most 3 times. |
| `coverage-review` | developer, reviewer | As `lead-dev-review`, with the check `npx vitest run --coverage --coverage.reporter=text-summary` (900 s) and the metric `{ after = "Lines        :", at_least = 80 }`: the line coverage of Vitest's text summary, which pads each label to 12 characters. |
| `timed-dev-review` | developer, reviewer | As `dev-review`, but the first wait has `seconds = 7200`: when it runs out the leader is told and the run waits again, at most 3 times; then the card is blocked and the leader told. |
| `unblock` | developer | Take from `blocked` (the cards an agent gave back) → give the developer → wait → Review → tell the leader. |

t-17355 (ADR-0125 Amendment E): the Review step of every one of these files draws a way for returned work, back to its own give to the
developer, `returned = { to = "give-developer", max = 2, note = "…" }`. The note tells the developer that the person returned the work, to
read the task again and to say in the report what is different now; the window puts it in its own language in a new draft. The work then
comes back through the whole flow (its check and its reviewer too). At a third Return of one run the card is set aside and the leader is
told once. A flow in force stays as it was signed until its owner sets it up again, and the owner can take the way out in Set up a flow.

