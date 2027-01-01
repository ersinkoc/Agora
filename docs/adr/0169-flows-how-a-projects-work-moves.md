# 0169. Flows: the person draws how a project's work moves, and the board's writer runs it

Status: Accepted 2026-12-10, with the schema of decision 8 (the maintainer's explicit answer to agent-224, 2026-12-10: "ADR-0169 + şema")
Date: 2026-12-10

Accepted with the schema of decision 8; the open questions' proposed answers stand.

Proposed by white/agent-106 for board task t-5521 (the maintainer's request, 2026-12-09). Builds on
[ADR-0155](0155-project-leaders-roles-and-presets.md) (leader, roles, presets, the owner's grant, team versions, one writer),
[ADR-0095](0095-a-project-has-a-kanban-board-and-a-task-can-be-dispatched-to-an-agent.md) (the board, Give),
[ADR-0148](0148-people-shape-the-board-and-agents-can-give-a-task-back.md) (task history, give back),
[ADR-0131](0131-an-idle-agent-can-ask-for-the-next-task.md) (automatic pickup, two-party opt-in),
[ADR-0125](0125-review-a-task-before-accepting-it.md) (only a person accepts a Review),
[ADR-0163](0163-board-cards-move-by-dragging-and-the-board-has-six-columns.md) (six columns),
[ADR-0096](0096-agora-offers-a-ready-helper-agent-instead-of-a-coding-agent-loop-of-its-own.md) (no coding loop of Agora's own),
[ADR-0156](0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md) and
[ADR-0091](0091-plan-limits-of-subscription-agents-are-shown-from-the-tools-own-output.md) (plan limits),
[ADR-0020](0020-approval-authority.md) and [ADR-0041](0041-signed-routed-commands.md) (signed
approvals; the hub cannot widen node policy) and the mesh tools (`docs/specs/mesh-tools.md`).

## Context

A project now has a leader and roles (ADR-0155), a six-column board (ADR-0163), Give and give back (ADR-0095, ADR-0148), Review
(ADR-0125) and automatic pickup (ADR-0131). What moves a task from one agent to the next is still a person, or a leader agent reading
messages and deciding. The maintainer wants the way work moves to be drawn once and run by Agora: one agent takes a task from the board,
one codes, one reviews; a blocked task goes back to To do; when one is done the leader is told and the next To do moves to Doing; a check
(tests pass, coverage at least X) decides whether the work goes on or goes back to the coder with a note.

Two things must not change: Agora writes no coding loop of its own (ADR-0096, the agents do the work), and no automation may grant
itself what a person must approve (ADR-0020, ADR-0125, ADR-0155 decision 3).

## Decision

1. **A Flow is data.** A flow is a small, declarative graph per project, as agents are data: no code, no expressions, no general
   language. It has a name, a format version, role slots and a list of steps with edges. Step kinds (the whole list for phase a, decision
   9):

   | Step | Does | Uses |
   |---|---|---|
   | `take` | picks the next task from a column (To do by default) and an optional label, by the board's order (rank, priority, creation, ADR-0148) | the board's writer |
   | `give` | gives the task to an agent bound to a role slot (or a named agent) | ADR-0095 Give, ADR-0155 gives |
   | `wait` | waits for a board fact: the task reported (`done` or Review), given back (`blocked`), a Review decided, or a time | board events only |
   | `check` | runs one command declared in the flow on the holder's machine, in its checkout; the outcome is true or false | decision 4 |
   | `branch` | goes one way on true, another on false | the step before it |
   | `move` | moves the card to a column (never into Done past a Review, never out of Review) | ADR-0163 board edits |
   | `message` | sends a fixed notice to the leader, a role or the person | mesh, ADR-0130 notices |
   | `ask` | waits for a person: the Review decision itself, or a plain "Go on?" card | ADR-0125, the approval cards |

   - An **edge** names its target step and may carry a **note**: fixed text from the flow, plus the failing check's output tail if the
     edge says so (decision 4). When a task goes back along an edge, the note is appended to the task's history and to the text given to
     the next agent, marked as the flow's note.
   - A **loop** is an edge back to an earlier step. Every back edge has a `max` (default 3, at most 10); past it the flow takes the
     edge's `exhausted` target (by default: move the card to Blocked and message the leader).
   - The **format** is TOML, the same in a file and on the wire. A flow can live in the repository (`.agora/flows/<name>.toml`) for
     review and history, but **a file is never run as it is**: the owner enables a flow in the window, which shows the parsed graph and
     signs its exact bytes (decision 5). A changed file is a new version that must be enabled again. The visual editor (phase b) edits
     the same TOML.
   - **One template per preset** ships with the release: `lead-dev-review` (Take from To do → Give developer → Wait reported → Check →
     true: Give reviewer → Wait reported → Ask (the Review decision) → Message leader → back to Take; false: back to Give developer with
     the check's output). A project starts from it or from an empty flow.

2. **The board's writer runs it.** A flow runs where the project's board and team are written (ADR-0155 decision 8): the hub for a shared
   project, the node's broker for a project on one machine. The runner is a state machine over board events: it advances only when a
   board fact it waits for is committed, and each of its actions is a board transaction the writer already knows (claim for a give,
   move, history, notice). It holds no agent, starts no agent and types nothing itself.
   - **Nodes stay autonomous.** If the writer is unreachable, the flow simply does not advance; every agent keeps running, and nothing
     waits on the flow to go on with the work in hand. With the hub unreachable, a shared project's flows pause, with no local fallback,
     as ADR-0131 and ADR-0155 do.
   - **One step at a time per task.** A flow run is keyed by (flow version, task). A task is in at most one run. The writer persists each
     run's current step, loop counts and budget use in the same transaction as the board change, so a restart resumes from the last
     committed step and never repeats a give or a check that was committed.

3. **Every step uses existing commands under the same approvals and grants.**
   - A **give** is ADR-0155's give, from the flow instead of a leader: the writer checks the task is open and not blocked, the target is a
     running agent of the project bound to the role slot at the current team version, and the reviewer is not an author
     (`task.reviewer_is_author`). The **receiving node** checks it as it checks a leader's give: the owner's signature on the flow's
     enable statement (decision 5) against its own trusted devices, the team version, the expiry by its own clock, and its own policy
     (decision 6). A machine whose signed commands gate typing still asks the person (`approval.grant_required`): an enabled flow does not
     stand in for a person's typing grant there. A give to an agent that skips permissions is refused unless the enable statement names
     `include_skip_permissions` (as ADR-0155).
   - **A flow never approves anything.** It cannot accept or return a Review (`ask` waits for the person's decision), answer an approval,
     start or stop an agent, change roles, edit a claimed task's text, or reach outside its project. When the template needs a helper,
     the leader asks with `agent_start` and the person approves it, as today.
   - **Mesh content stays untrusted.** A branch reads only a `check`'s exit status and declared metric (decision 4) or a board fact the
     writer itself committed (reported, given back, Review decided). What an agent writes in a message, a report or a task never chooses a
     branch. A report's text is passed on to the next agent as data, marked as the agent's, as task text is today.

4. **A check runs on a node, only under that node's policy, signed by the person who enabled the flow.**
   - The flow declares the command as an argument list (`argv`, no shell), its working folder relative to the holder's checkout, a time
     limit (default 10 minutes, at most 60) and how its outcome is read: the exit status (0 is true), or a metric read from its output by a
     declared pattern and compared with a declared bound (for example coverage `>= 80`).
   - The writer sends `FlowCheckRun { project, flow version hash, step id, task id, agent }` to the holder's machine. The node runs it
     only if its policy allows checks (decision 6), the enable statement's signature checks, the step and its `argv` are in the signed
     bytes (the node reads them from the signed flow, never from the request), and the agent's checkout is the task's. It runs as the
     node user, in the agent's checkout, with the agent's confinement when the agent is confined, a clean environment (no node secrets;
     only `PATH`, `HOME` and the flow's declared variables), output capped at 64 KiB, and at most one check per agent at a time.
   - It answers `FlowCheckResult { outcome, metric?, exit status, output tail }`: the tail is at most 4 KiB, with the node's known secret
     values replaced (ADR-0089 Amendment A). The writer keeps the tail with the run, not in the event store's hot path, and passes it on
     only along an edge that asks for it.
   - A check is not a person's approval and widens nothing: it runs the same commands the agent could run in its own checkout. Running
     them as the node, outside the agent's own approvals, is why the owner signs the exact `argv` and the machine opts in.

5. **Enabling a flow is the owner's signed statement.** `FlowEnable { project, flow bytes, flow version hash, role slot bindings,
   budget, expiry, include_skip_permissions }` is signed by the owner's device, under its own signature domain, at the next team version
   (ADR-0155 decision 4). The writer accepts it only from the owner; the nodes keep it as they keep team statements and refuse a give or
   a check whose flow is not the one in force at the team version they kept. Changing the leader does not end a flow; changing the flow,
   the owner's Stop or the expiry does. Members do not enable flows in this version.

6. **Two parties turn it on, as ADR-0131.** The owner enables a flow per project; each machine opts in with its own policy
   `flow = off | give | give_and_check` (default `off`). `give` lets the flow's gives reach this machine's agents; `give_and_check` also
   runs its checks here. The window shows which machines take part before the owner signs.

7. **Limits, stop and audit.**
   - **Budget** in the enable statement, checked by the writer before each step: tasks taken per run of the flow (default 10), steps per
     task (default 50), checks per hour per project (default 20), wall time (default the expiry, at most 24 hours, as ADR-0155 grants).
     When the project shares its plan limits (ADR-0156) and the holder's route is `critical` or `exhausted`, the flow does not give a
     new task on that route; it messages the leader instead. A spent budget pauses the flow and tells the person.
   - **Stop** in the window (on the flow and on each card's run) and `agora flow stop` on a machine stop it at once: no new step starts;
     work already given stays with its agent, as a leader's give does (ADR-0155 decision 4, replacement race); a check already running is
     ended and its result dropped.
   - **Audit.** Every step is in the task's history as the flow's, "for <person who enabled it>": which step, which edge and why (the
     check's outcome or the board fact), with the loop count. The writer records `FlowChanged` (enabled, stopped, budget spent,
     expired) with the signing person and device.
   - **What the person sees.** On a card: the flow's name, the current step, how many times it went back and the last note, with Stop.
     On the board: which flow runs and its budget left. Words follow the UI vocabulary (Flow, Step, Went back, Stop); never "runner",
     "statement" or "mesh" on screen; strings in `locales/`.

8. **What needs schema** (append-only, the maintainer's OK), and what does not:
   - Schema: `FlowEnable` and `FlowStop` (window commands, hub- or broker-handled), the flow's stored form and `FlowChanged` (event),
     `FlowCheckRun` and `FlowCheckResult` (writer to node), an optional `TaskFlowRun` on `TaskSnapshot` (flow, step, loop count, last
     note), the capabilities `flow.v1` (writer) and `flow.check.v1` and `flow.give.v1` (node), and error codes (`flow.not_enabled`,
     `flow.budget_spent`, `flow.policy_off`, `flow.check_refused`, `flow.check_timeout`, `flow.stale_version`). Golden fixtures for each.
   - Not schema: the TOML format itself (versioned by its own `format` key and checked by one parser shared by the writer and the
     node), the templates, the window's run view and the editor.

9. **Phases.**
   - **(a)** The data, the runner and the node's check for linear flows with `take`, `give`, `wait`, `check`, `branch`, `move`, `message`,
     `ask` and loop-back, one template (`lead-dev-review`), the run view on the card. One project and fake agents first.
   - **(b)** The visual editor over the same TOML (drag nodes, draw edges, set notes and limits), with the parsed graph and the signing step
     unchanged.
   - **(c)** More step kinds, each its own small decision: parallel branches, a check that reads a declared field of an agent's report as
     data, timers across tasks, flows that span projects (not planned).

## Security

New threat-model rows, added to `docs/security/threat-model.md` when this is built (numbers fixed then; T129 is taken by ADR-0168's
proposal):

| Threat | Mitigation |
|---|---|
| **Flow-triggered commands.** A check runs a command on a machine without a person at the keyboard: a compromised hub, a member or an agent changes the command, the folder or the flow; an agent edits `.agora/flows/` in the repository | The node runs only an `argv` inside the flow bytes the owner's device signed, read from the signed copy, never from the request or the repository file; a changed file is not run until the owner signs it again. The machine's own `flow = give_and_check` is needed; the hub cannot set it (ADR-0020). Clean environment without the node's secrets, the agent's confinement, time and output caps, one check per agent; the output tail is redacted and passed on as untrusted text. **Residual:** the command itself is whatever the owner signed; a check that runs the project's own test scripts runs code an agent may have changed, as the agent's own run of them would. |
| **Loops and runaway work.** A flow sends a task back and forth without end, gives tasks faster than agents finish, or keeps a plan limit pinned | Every back edge has a `max` (at most 10) and an `exhausted` target; per-flow budgets (tasks, steps, checks per hour, wall time) checked by the writer before each step; the give rates of ADR-0155 (1 per second, 30 per minute per project); ADR-0156's plan levels stop new gives on a critical route; Stop on the window and the machine. |
| **Untrusted content choosing a branch, or a flow widening authority.** An agent writes "tests pass" in a report or a message; a flow tries to accept a Review, approve a card or reach a machine that did not opt in | Branches read only a check's exit status or declared metric and board facts the writer committed; a flow has no action that accepts, approves, starts, stops or edits a role; gives and checks are checked again by the receiving node against the owner's signature, the team version, the expiry and its own policy; a give to a machine whose signed commands gate typing still needs the person's grant. |
| **The budget and the stored run.** A writer restart repeats a give or a check; a forged `FlowCheckResult` picks a branch | Run state is committed with the board change, keyed by flow version and task, so a committed step is never repeated; a check result is accepted only from the machine it was sent to, for the step and task it named, once; a node that lies about its own check result can only mislead a flow on work it already holds. |

## Alternatives considered

- **A small script language** (loops, variables, expressions). Rejected for now: it is code, needs its own sandbox, and a graph of
  fixed step kinds covers the maintainer's cases. Phase (c) adds step kinds instead.
- **The leader agent runs the flow** by reading the flow and acting through its grant. It needs no runner, but branches would be chosen
  by a model reading untrusted text, and a leader that stops stops the flow. The flow should be the same every time.
- **Each node runs the flows of its own agents.** It fits autonomy, but a flow spans agents on several machines and needs one place that
  orders board changes; that place already exists (the writer).
- **Run the repository's flow file directly.** Rejected: an agent can write the repository, so it could change what runs.

## Open questions for the maintainer

1. Accept the step list of decision 1 for phase (a), and the writer as the runner (decision 2)?
2. Checks run by the node in the agent's checkout under `flow = give_and_check` (proposed), or only by asking the holder agent to run the
   command and report (no node-side command, but the outcome is then the agent's word, which decision 3 forbids to branch on)?
3. Budget defaults (10 tasks, 50 steps per task, 20 checks per hour, 24 hours at most)?
4. Flows in the repository as reviewable files that the owner signs (proposed), or only in the hub?
5. The schema list of decision 8.

## Build order (when accepted)

1. Schema (decision 8), golden fixtures, error codes; `docs/specs/protocol.md`, a new `docs/specs/flows.md` for the TOML format.
   Built (t-6001, 2026-12-10): `schema/agora/v1/flow.proto`, CommandRequest 214–216, CommandOk 102–103, Event 132,
   `TaskSnapshot.flow_run` (18), the signature domain `agora-flow-enable-v1`; the check request carries the signed statement, so the node
   reads the `argv` from it and never from the request.
2. The TOML parser and validator (shared crate code, no I/O), with tests for every step kind, loop caps and malformed flows.
   Built (t-6002, 2026-12-11): `agora_core::flow::parse`, refusing a flow whole with a stable code (`docs/specs/flows.md` "What a
   reading refuses").
3. The writer's runner on the node's broker (one-machine project) with fake agents; then on the hub for shared projects.
4. The node's `FlowCheckRun`, policy key, confinement and redaction; threat-model rows.
5. The window: enable and sign, the run view on cards, Stop; screenshots in both themes; locale strings. Then phase (b).

## Amendment A: the hub runs a shared project's flow (Accepted 2026-12-11, t-6269)

Accepted 2026-12-11 with its schema (the maintainer, 2026-12-11, to agent-224: "evet", answering decisions 23, 24 and ADR-0175). Proposed the same day by mac/agent-75 for t-6269 (build step 3's
second half, "then on the hub for shared projects"; the shape agreed with agent-224). Q1 (a task history kind for a flow's steps) was approved on
2026-12-11 and is listed here only so the schema step is one.

Today a flow runs only on a machine's own board (t-6003 S3b, S3b-3c). For a shared project the hub is the board's writer (decision 2), so
it is the runner there, with `agora_core::flow_run::Runner` and the broker's flow helpers unchanged. The hub already holds the board, the
team and the owner's devices; it lacks three things a node needs to check the hub's steps without trusting it.

### Decisions

1. **The nodes keep a shared project's flow from the owner's own statement, relayed (no new message).** When the hub takes the owner's
   `FlowEnable` for a shared project, it relays the same `FlowEnable` (the signed `FlowStatement`) to each of the project's machines
   that agreed on `flow.shared.v1` (decision 3), after the team statement, and again after the team statement on every new link; it
   relays a `FlowStop` the same way.
   - A node keeps the statement for that shared project only after it checks it as it checks a statement for its own board
     (`flow_statement_vouched`: one of the owner's devices this node trusts, the hash, the expiry by its own clock), and only when its
     `team_version` is not above the team version this node keeps for the project and not below the flow it already keeps (no roll
     back). It keeps at most one flow per project, beside the kept team statements, across a restart.
   - It drops it on a relayed `FlowStop` naming it, on a newer statement that replaces it, and at its expiry; dropping ends the flow's
     running checks here with no answer (decision 7). A stop only narrows, so taking it from the hub widens nothing; a hub that withholds
     it can only do what withholding a give already does.
   - Rejected: a `TeamChanged.flow` field (a new field for what the existing signed message already carries).
2. **A flow's give says it is the flow's: `TaskDispatch.flow_give = 10`.** `FlowGive { bytes flow_sha256 = 1; string slot = 2;
   uint64 team_version = 3; }`, set only by the hub, beside `by_user` `flow:<name>`. The receiving node checks it against the statement
   it keeps (decision 1), never against the hub's text: the machine's policy `flow` is `give` or `give_and_check`
   (`flow.policy_off`); the kept flow's hash equals `flow_sha256` (`flow.stale_version`); not expired by its own clock; the agent is
   bound to `slot` in the statement and running in the project; an agent that skips permissions only with `include_skip_permissions`;
   and the gate as for any routed command (`approval.grant_required` where typing is gated: an enabled flow is not a person's typing
   grant). A dispatch carrying it with `leader_give`, `leader_transfer` or a non-zero `replace_claim_revision` is refused. The node
   records each flow give it delivered (task, agent, flow) as long as the flow is kept: that record is the holder of decision 4, or the
   agent's own report is (Amendment K).
3. **A node opts in to a shared project's flows: the capability `flow.shared.v1`.** Offered by a node whose policy `flow` is `give` or
   `give_and_check` and that understands decisions 1, 2 and 4. The hub relays a shared project's `FlowEnable`/`FlowStop`, a flow give
   and a `FlowCheckRun` only to a node that agreed on it, so a node of an older release, which would read a `flow_give` it does not
   know as a plain dispatch, never gets one. The hub offers `flow.v1` to windows once it runs shared projects' flows.
4. **A shared project's check is for the holder the node itself recorded.** The hub sends `FlowCheckRun` (unchanged) to the holder's
   machine. The node takes it as today (T136), with its two node-board sources replaced for a shared project: the flow in force is the
   statement it keeps (decision 1), and the holder is its own record of the flow give it delivered for that task to that agent under that
   flow (decision 2), or its own record that this agent, bound to a slot of that flow, reported the task (Amendment K), never the hub's
   word. A hub cannot aim a check at an agent that neither got the task from the flow nor reported it itself.
5. **Q1: `TaskHistoryKind.TASK_HISTORY_KIND_FLOW_STEP = 20`** (approved 2026-12-11). The writer records each step it took on the task:
   the actor `flow:<name>`, for the person who enabled it, and the text "<step> · <why> · went back <n>", where why is the check's outcome
   or the board fact (decision 7's audit). A node's own board writes it too.

### What the hub does (no schema)

The hub handles `FlowEnable`/`FlowStop` for a shared project itself, from the unscoped owner only (as the team commands): the signature
over `agora-flow-enable-v1` against the owner's devices it registered, `runnable`, the slots equal to the team's bindings, and the next
team version; it keeps the flow with the team and records `FlowChanged` (writer empty) and `Snapshot.flows`. Its runner commits each run
with the board change it makes in one transaction, so a restart resumes from the last committed step and never repeats a give or a
check; it is driven by committed board changes and a timer. A message to the person is kept in the hub's log, as a node's board keeps
it, until the window has a place for it (the follow-up stays); when the project shares its plan limits and the holder's route is
`critical` or `exhausted`, the flow messages the leader instead of giving. Shared cards carry `TaskSnapshot.flow_run`.

### Schema (the maintainer's OK)

- `TaskDispatch.flow_give = 10` and the message `FlowGive` (decision 2), in `commands.proto`, with golden fixtures.
- `TaskHistoryKind.TASK_HISTORY_KIND_FLOW_STEP = 20` (decision 5, approved).
- The capability `flow.shared.v1` (decision 3) in `agora_protocol::handshake`.
- Numbers checked against `main` at cdd53b406 and the proposals in flight (no other user of `TaskDispatch` 10 or history kind 20).
- Built (t-6269 schema step, 2026-12-12): `FlowGive` sits in `flow.proto` beside the other flow messages, carried by
  `TaskDispatch.flow_give` (10); `FLOW_STEP` (20); `flow.shared.v1`, named and offered by neither side; fixtures under
  `schema/fixtures/flow/` and `v1/`. Inert until the build steps: the hub refuses a client's `flow_give` whatever its role, and a node
  answers one `protocol.capability_missing` `flow.shared.v1`.
- Built (S3d-1a, the hub's part of S3d-1): the hub takes and stops the unscoped owner's flow for a shared project (`Route::SharedFlow`,
  `Hub::shared_flow_command`), keeps it with the board's team and its state, and records `FlowChanged`.
- Built (S3d-1b): the relay after each team statement the node answered (`Router::send_shared_flow`, only over `flow.shared.v1`), the
  node keeping the statement in `hub-teams.json` (`HubTeams::take_flow`, `drop_flow`), and the hub refusing a client's shared-project
  flow that names a machine. Dormant until a node offers `flow.shared.v1` (S3d-4).
- Built (S3d-2): the decision of a step shared by a machine's driver and the hub (`agora_mesh::flow_drive`, S3d-2a; the stored run
  `agora_mesh::flow_store`, S3d-2b-1), and the hub's runner (S3d-2b-2): every second, each step stored with its card change, its
  `FLOW_STEP` history and the run in one `store_board`, the owner's device checked before each step, messages as mesh posts from
  `flow`, and a give or a check paused until S3d-3 and S3d-4. `TaskSnapshot.flow_run` on shared cards came with
  `TaskChanged.flow_run` (below).
- Built (S3d-3a): the node's half of decision 2. A carried `flow_give` is checked against the statement and team the node kept
  (`hub-teams.json` now keeps the statement's members and roles), dispatched as `flow:<name>` through the shared claim with the hub's
  reference, and recorded as delivered beside the kept flow (the holder of decision 4), dropped with it. Dormant until S3d-4.
- Built (S3d-3b-1): the hub's half of decision 2. The runner gives to the first bound agent running on a machine that agreed on
  `flow.shared.v1` (the router carries a `flow_give` to no other), with a reference bound to the run (`dispatch_ref::FlowBound`); the
  machine's claim with it goes on only while the run is the one given from and stores the run with the give in its own transaction.
  One give in flight per flow; a refusal pauses the run, refused; a give that may go later is tried again. A hub restart forgets a
  give in flight, so a card its machine claimed meanwhile is refused at the next give (the threat-model row comes with S3d-5).
- Built (S3d-3b-2): the plan-limit route. A candidate whose route's deciding reading, in the project's plan-limit view (ADR-0156), is
  exhausted, or fresh and critical, is passed over; with no other, the give waits and the project's leader is told once, by the
  flow's post. Nothing known about a route is not a reason to wait.
- Built (S3b-3, the restart edge): while the shared flow is enabled and its unpaused run stands at a `give` step not made yet with a
  card (or its review task) in hand, that card is claimed only with the give's reference bound to that run; any other claim of it, by
  an agent, by a person's dispatch, or with a reference a hub restart lost, is refused `flow.not_enabled` `reason` `giving`, and the
  runner gives it again with a fresh reference. A paused flow leaves the card to people as before.
- Built (S3d-4a): the node's half of decision 4. The uplink takes the hub's `FlowCheckRun` for a shared project on a link that agreed
  `flow.shared.v1` and answers it when the check ends; the node's checks read the flow in force from the statement it keeps and the
  holder from its own record of the give, so a hub cannot aim a check at an agent the flow did not give the task to. Dormant until a
  node offers `flow.shared.v1` (S3d-4c, built); the hub sends checks in S3d-4b.
- Built (S3d-4b): the hub's half of decision 4. The runner stores a check as sent with its history, then routes `FlowCheckRun` to the
  machine of the agent it gave the task to (`flow.shared.v1` only); the answer is taken once, for that check only, through
  `agora_mesh::flow_drive::check_answered`, which a machine's own board now uses too. A refusal pauses the run (refused); no answer in
  the check's time and a margin, a lost link or a hub restart pauses it as lost, never sent again by itself.
- Built (S3d-4c): live. A node with a mesh offers `flow.shared.v1` under its policy `flow = give | give_and_check`, and the hub agrees
  on it. `crates/agora/tests/shared_flow.rs` runs it end to end over real links (a hub on its database file, two nodes, fake agents):
  a machine whose policy is off is never given work; a give, its report and the check on the holder's machine; a hub restart while
  a give is on its way (the claim with the lost reference refused, the card given again and carried out once); and a stop between
  a give's claim and its record (the give refused, no check after). A debug build's seam (`AGORA_TEST_FLOW_GIVE_PAUSE`, compiled out
  of a release build) holds a give at those points. T136 and T143 in the threat model.
- Built (S3d-5, t-6476): the hub offers `flow.v1` in the unscoped owner's `Welcome` (the only window `Route::SharedFlow` takes), and
  that window offers the shared board's Flow page by it: set up and signed, watched, stopped. Set up a flow keeps Start off, saying
  why, while the flow waits for a Review decision on a board without Review (the writer refused it, worded as a refused text).
  `scripts/e2e-flow-shared.mjs` runs it through the window against a real hub and two nodes with fake agents: the give to the
  developer on the other machine, the check passing there, the review given to the reviewer on the first, the owner's Accept, Stop.
- Built (`TaskChanged.flow_run` = 7, accepted by the maintainer with its schema in the sixth round of `docs/backlog/decisions.md`): a
  shared card shows its run. The hub states it on each change of the board it stores, and restates a card whose run alone moved
  (`Hub::store_board`), the restatement moving no claim revision in the hub's view or the window's, so a checkpoint, a transfer or a
  handoff held to it stays; what it last stated is read from its view, so a restart states nothing again. The snapshot's
  `TaskSnapshot.flow_run` comes from the same view; a scoped window that sees the card gets it whole, and the window draws `last_note`
  as plain text on both kinds of board.

### Build order

S3d-1 the hub's enable and stop with the relay (decision 1) and the node keeping the flow; S3d-2 the hub's runner (take, move, message,
wait, ask, branch, history); S3d-3 the give (decision 2); S3d-4 the check (decision 4), and in S3d-4c an end-to-end
test with fake agents on two machines, the docs and the threat-model rows (T136 for a shared project, T143 for a hub-carried give)
before it goes live; S3d-5 the hub offers `flow.v1` to windows.
The used counts on `FlowChanged` (tasks taken, checks this hour) stay a follow-up.

## Amendment B (Accepted 2026-12-12): a flow's message to the person reaches them (t-6497)

Status: Accepted 2026-12-12 with its schema (the maintainer, 2026-12-12: "11 öneriyi de kabul ediyorum"); proposed by agent-227 at agent-224's request, for the follow-up "A flow's message to the person on a machine's own board is only
in the node's log"). It is a schema change, so nothing is built until the maintainer's OK.

A `message` step with `to = "person"` (decision 1's table, `docs/specs/flows.md`) is meant for the person who enabled the flow. Today
it reaches nobody: a machine's own board writes it to the node's log, and the hub's runner of a shared project writes it to the hub's
log (`agora_mesh::flow_drive`, `MessageTo::Person` has no recipients).

### Why an existing message cannot carry it

- `PersonalNotice` (ADR-0130 Amendment B) and `ProjectNotice` carry no text, and both mean that a task was accepted
  (`report_revision`, `accepted_ms`). A window that predates this would show a flow's message as "A task you gave · task accepted":
  reusing either changes the meaning of a published message.
- `TaskFlowRun.last_note` is one card's last edge note (`Runner` sets it from the edge it took). The next step replaces it, it is
  read by everyone who reads the board, and nothing tells the person it changed.
- A mesh post to the project's channel reaches the project's agents as well, and an agent must not take the owner's words for the
  owner as its own instructions.

### Decisions

1. **The writer says that a message step was taken, without its text or its recipient: `Event.flow_person_message = 140`.**
   `FlowPersonMessage { string project_id = 1; bytes flow_sha256 = 2; string task_id = 3; string step_id = 4; uint64 at_ms = 5; }`,
   sent by a node after its driver took a `message` step with `to = "person"` on its own board, only to a hub that agreed on
   `flow.person_message.v1` (both sides offer it; an older hub gets the node's log line only, as today). The hub takes it only when:
   - the flow it holds in force for that writer and project (`Snapshot.flows`, the writer's last `FlowChanged`) has that
     `flow_sha256`;
   - `step_id` names a `message` step with `to = "person"` in that statement's TOML, as `agora_core::flow::parse` reads it. The text
     is that step's `text`, from the signed bytes;
   - the recipient is the person whose device signed that statement (`FlowStatement.signer_device_id`, from the hub's own records of
     devices), never a person the node names.

   Anything else is dropped and logged. A machine can neither write its own words to the owner nor choose who reads them. The worst
   it can do is say again what the owner's own statement says, bounded by decision 3.
2. **The person reads it with their notices: `PersonalNoticesPageResult.flow_messages = 3`.**
   `repeated FlowPersonNotice flow_messages = 3`, where `FlowPersonNotice { string notice_id = 1; string project_id = 2; string task_id = 3;
   string flow_name = 4; string text = 5; uint64 created_ms = 6; }`.
   - The page's cursor (`after_created_ms`, `after_notice_id`) runs over both lists in one order, and `limit` counts both. A notice of a
     project the person can no longer read is left out of every page, as for `notices`.
   - The existing hint `PersonalNoticesChanged` tells the person's windows to read their page. A window that predates this ignores
     field 3, so it never shows a flow's message as an accepted task.
   - The text is the owner's own, from the statement they signed, shown as plain text.
3. **Bounds.** `notice_id` is stable over the writer, the project, the hash, the task, the step and `at_ms`, so an event replayed after a
   reconnect adds nothing. The hub keeps at most 50 flow messages per person, apart from the 50 accepted-task notices so neither pushes
   out the other, the oldest going first. They count in the 10,000 rows kept with the channel notices, for 30 days.
4. **The hub's own runner** (Amendment A, a shared project) writes the same row for the person who signed the statement in force when
   it takes such a step, instead of its log line. No event is needed, since the hub is the writer.
5. **The window** shows a flow's message in Team chat beside "A task you gave", as "‹flow›: ‹text›" with the task's link. That is one
   en/tr string. The terminal client lists it with the personal notices.

### Schema (for the maintainer's OK)

| Item | Where | Checked free on `main` |
|---|---|---|
| `FlowPersonMessage` (5 fields), `Event.flow_person_message = 140` | `flow.proto`, `events.proto` | 137 is the last arm; ADR-0176 proposes 138 and ADR-0125 Amendment C 139 |
| `FlowPersonNotice` (6 fields), `PersonalNoticesPageResult.flow_messages = 3` | `commands.proto` | the result ends at `more = 2` |
| capability `flow.person_message.v1` | `agora-protocol` handshake | not used |

Append-only, with golden fixtures for both messages. The threat model's T136 row gains: "a machine names a flow's message to the person
by its step; the hub takes the text and the recipient from the owner's signed statement".

### Built

- **Step 1, the schema** (t-6526): `FlowPersonMessage` and `Event.flow_person_message = 140` (gated on `flow.person_message.v1`),
  `FlowPersonNotice` and `PersonalNoticesPageResult.flow_messages = 3`, the capability named and offered by neither side, golden fixtures
  in `schema/fixtures/flow-person-message/`. The hub's projection keeps nothing of the event and no window gets it.
- **Step 2, the hub** (t-6526): the hub agrees on the capability. A machine's event is kept by `agora_hub::hub::flow_person` only as
  decision 1 says, the signature checked again with the device's key on the hub (a device revoked or forgotten drops it), the task id
  bounded, a time more than 5 minutes ahead of the hub's clock dropped and at most 60 kept per machine, project and step in an hour (so a
  machine saying a valid step again and again with new times cannot flood the person's rows); the runner's `Write.to_person` (`agora_mesh::flow_drive`) carries each message step to the person, which the hub's own runner
  keeps for the person who enabled the flow in the step's commit (decision 4). The rows, their 50 per person apart from the accepted
  notices, and the page over both lists are `agora_hub::project_notice`. The node's log keeps its line until the node step sends the
  event.
- **Step 3, the node** (t-6526): a node offers the capability, and its driver tells the hub each `message` step to the person after the
  step's commit (`LocalBoards::tell_person`, with the team's and flows' events; kept through a restate, which does not say it again).
  A hub that did not agree gets it without its body. The node's log keeps its line as before.
- **Step 4, the window and the terminal client** (t-6526): Team chat shows each of the newest five flow messages as its own row, beside
  "A task you gave": "Flow ‹name› · to you" and the time, then the text as one plain line (the whole text its tooltip), with the task's
  project and title; like the notice rows it opens nothing, so the task's link is its title (`TeamChat` `FlowRow`, `flowRows` in
  `apps/web/src/net/notices.ts`; screens `docs/ux/screens/team-chat-flow-message-{dark,light}.png`, from
  `scripts/screenshots-flow-message.mjs`). Like those rows it is in the right sidebar's Team chat only, not yet in the Team chat
  place or the phone's (`docs/backlog/follow-ups.md`). The terminal client lists them the same way (`agora_tui::traffic` `flow_rows`). Both read the page's
  next cursor as the later of each list's last row. A window or terminal client from before this step shows none of them and pages
  after its last notice only: past a page that holds flow messages it may read some rows again or stop before the last page.

### Alternatives considered

- **A text field on `PersonalNotice`.** Rejected: an older window would show the row as an accepted task.
- **The node sends the text and the person.** Rejected: a machine could then write any words to any person of the hub. The step id
  is enough, because the hub holds the signed statement.
- **A mesh post to the project's channel.** Rejected: the owner's words would reach the agents as a channel message.

## Amendment C (Accepted 2026-12-13): a shared flow's give carries its note (t-6624)

Status: Accepted 2026-12-13 (the maintainer: "hepsi önerdiğin gibi, 39 ve 47 hariç", [seventh round, item 35](../backlog/decisions.md#decided-waiting-on-the-build), option (a)).
The maintainer approved the additive schema below for t-6269 S3d-3b.

On a machine's own board the node gives a card with the note of the edge that led to the give (`note`, fixed text the owner signed)
and, where that edge keeps it, the failing check's output tail (`tail = true`, at most 4 KiB, untrusted data), each in a block of its
own after the task (`agora_mesh::dispatch::build_flow_prompt`). The hub's runner of a shared project decides the same give with the
same note (`flow_drive::Give.note`), but `TaskDispatch` and `FlowGive` have no place for it, so the shared give goes without both. A
flow whose loop says "The tests failed. Their output is below." gives the developer the card again with neither the sentence nor the
output.

### Why an existing field cannot carry it

- `TaskDispatch` carries ids and references only; its prompt is the node's own template around the card's title and detail.
- The card's detail is the task's own text, read by everyone who reads the board, and changing it for one give changes the task.
- `TaskFlowRun.last_note` is on the shared card, but the hub writes it, and the node marks the note as "set up and signed by the owner":
  it must not show the hub's text under that line.

### Decisions

1. **The give carries the note's text, and the node shows it only if the owner signed those very words: `FlowGive.note = 4`.** The
   text of the note the run carries to this give (`RunState.carried`), at most 1024 bytes, empty when it carries none. The node
   compares it byte for byte with the `note` of every edge in the statement it keeps in force (the one the give is already checked
   against, as `agora_core::flow::parse` reads it); a note no edge of that TOML has refuses the give (`invalid`). So a hub can choose
   at most which of the owner's signed notes goes with a give, never its words, and the node's line "a note from this project's flow,
   which the project's owner set up and signed" stays true.
2. **The check's tail goes as data: `FlowGive.check_tail = 5`,** at most 4096 bytes (more is `invalid`), set only when the carried note
   asks for it (the edge's `tail = true`), else empty; the node refuses a tail when no edge of the kept flow has `tail = true`. It is
   the tail the hub got in the check's `FlowCheckResult`, already redacted by the machine that ran the check. The node puts it in the
   prompt as `build_flow_prompt` does today: untrusted output, never instructions, as the task's own text is.
3. **Older nodes.** The fields ride the existing `flow.shared.v1` give. An older node ignores them, so its agent gets the card as
   today, without the note. No new capability is needed: nothing an older node does with the give changes.

### Approved schema

| Item | Where | Checked free on `main` |
|---|---|---|
| `FlowGive.note = 4`, `FlowGive.check_tail = 5` (strings) | `flow.proto` | `FlowGive` ends at `team_version = 3` |

Append-only, with a golden fixture for a give with a note and a tail. The threat model's T143 row gains: "a give's note is shown only
if it is one of the owner's signed notes of the kept flow; the check's tail is untrusted data, at most 4 KiB".

### Alternatives considered

- **Naming the edge (its step and key) instead of the text,** as Amendment B names a message by its step. The run does not keep which
  edge left the note it carries (`RunState.carried` is the text and tail only, and a give may come several steps after the edge), so
  this would change the stored run as well as the schema, for no narrower bound: either way the hub picks among the owner's signed
  notes.
- **The node finds the note itself.** It cannot: it does not run the flow and does not know which edge the hub's run took.
- **Leaving it out** (today). The loop "tests failed, here is the output" then gives a card with no reason, which the owner signed to
  avoid.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- The threat-model rows landed as T136 and T143 (T129 is ADR-0166's). Built: phase (a) and most of (b); not built: `agora flow stop` (decision 7; cards t-6677, t-6696).
- Amendment A: the lines that say a shared flow's steps wait on a later decision are overtaken by Amendment B and ADR-0176; a node's own board does not yet write `FLOW_STEP` (card t-6661).
- Amendment B: "nothing is built until the maintainer's OK" is stale: Accepted 2026-12-12 and built (`5a60bd151`, `5094c9ca4`, `5977009d7`, `caccb6740`).
- Amendment C: built through the hub's answer to the machine's claim, not through `FlowGive.note`/`check_tail` (t-10570, 2026-12-18; the maintainer's leader, agent-224, chose this smaller path): the claim's answer already carried a reopened card's note and tail (t-6674, `flow_note`, `flow_check_tail`); it now carries them for every give, and the machine shows the note only if it is one of the owner's signed edge notes of the flow in force and the tail only if such an edge asks for one (`flow_give_prompt`). The two schema fields stay unbuilt; decisions 1 and 2's checks hold as built.
- Decision 1's "one template per preset": since t-11010 (2026-12-19, the maintainer's wish relayed by agent-224) the release ships six
  templates, `lead-dev-review` among them unchanged, in `manifests/flows/`. Set up a flow offers them as cards. They are ordinary flows of
  format 1: no step kind, schema or check is added, the owner still signs the exact bytes, and the node's tests read the same files
  (`docs/specs/flows.md`, "The templates Set up a flow offers"). Since ADR-0125 Amendment E (t-17355) every one of them,
  `lead-dev-review` too, draws a returned Review: back to Give developer, at most twice.

## Amendment D. Several flows per project (t-11088)

Status: Accepted 2026-12-19 (the maintainer, about 12:05, relayed by agent-224: "up to 8 flows, good idea; they must not take the same
card, tasks are single; schemas yes"; as written, the schema OK given: `FlowStatement.replaces_flow_sha256 = 14`, `Subscribe.many_flows
= 6`, `flow.many.v1`, `flow.overlap`, the domain `agora-flow-enable-v2`)
Date: 2026-12-19
Task: t-11088

Proposed by gmktec-ubuntu/agent-59 for the project leader (agent-224). The maintainer said yes to the idea on 2026-12-19 (relayed by
agent-224, from t-11010's report), to be built after ADR-0024 Amendment C's navigation steps. This record was for his decision on its
details and on the schema below (given, see Status). Built after ADR-0024 Amendment C's S1 to S8 unless a slice is free earlier,
the schema step first.

**Why.** Today a project keeps one flow in force: enabling another replaces it (decision 5, `FlowChanged` `REPLACED`), and every node
refuses a give or a check of any flow but "the one in force at the team version it kept". A team often wants two at once: bugs through
one developer whose tests decide, features through develop and review, given-back tasks through a third (the templates of t-11010).

**1. What changes.** A project may keep up to **8** flows in force at once, each enabled, stopped and budgeted on its own:

- **Adding or replacing is the owner's signed choice.** A statement names the flow it replaces, or none to be added beside the others. The
  choice is signed: a hub that turned a replacement into an addition would keep running a flow the owner meant to end (widening), so it
  cannot be an unsigned field of `FlowEnable`. A statement signed under today's domain (`agora-flow-enable-v1`) keeps today's meaning: it
  replaces every flow in force for the project.
- **Each flow its own budget and use.** `FlowBudget` stays per statement; the writer's `FlowUse` is already keyed by `flow_sha256`. A
  check counts against its own flow's `checks_per_hour`, on the writer and on the machine that runs it.
- **One task, one run** (decision 2 stays): a card already in one flow's run is never taken by another.
- **Stop** names the flow by hash, as `FlowStop.flow_sha256` already does; it stops that flow only.
- **A node keeps the set** of flows in force per project, each with its statement. A `FlowGive` or `FlowCheckRun` names its flow by
  hash (it already does), and the node checks that the hash is one of the set at the team version it kept; otherwise
  `flow.stale_version`, as today.

**2. The overlap rule: two flows never compete for the same cards.** At enable the writer (and each node, from the statements it keeps)
refuses a new flow if any of its `take` steps could take a card that a `take` step of another flow in force could take: the same column,
and the same `label` or either without a label. A flow replacing another is compared with the rest only. Refused with a new error code
**`flow.overlap`** (parameters `flow`, the name in force it overlaps, and `step`, the new flow's `take` step). With no overlap allowed, the
board's order never decides silently which flow gets a card; the person gives the flows distinct labels (for example `bug` and `flow`).

**3. Schema (additive; the maintainer's OK).** Field numbers are proposals; the leader confirms them from the reservations.

- `FlowStatement.replaces_flow_sha256 = 14` (`bytes`): empty means added beside the flows in force; 32 bytes name the flow in force it
  replaces. Read only under the new signature domain below.
- A signature domain **`agora-flow-enable-v2`**: the v1 signed bytes followed by `F(hex replaces_flow_sha256 or "")`. A device signs v2 only
  for a writer that agreed `flow.many.v1`; a v1 statement keeps meaning "replaces all". Golden vectors in
  `schema/fixtures/signing/flow-enable-v2.json`, written by a separate implementation as v1's.
- A capability **`flow.many.v1`**: a writer (hub, a node's broker) that keeps several flows; a node that keeps the set and checks gives and
  checks against it. The window offers "add beside" only where the board's writer and every machine with the project's agents agreed it;
  elsewhere Set up replaces, as today.
- `Subscribe.many_flows = 6` (`bool`): the window reads several `FlowInForce` per board in `Snapshot.flows` (already `repeated`, one per
  board today). An older window, without it, is sent the flow enabled last on each board only, so it never shows a list it cannot draw.
- `FlowState` gains nothing: a replaced flow is `REPLACED`, a stopped one `STOPPED`, as today.
- Error code `flow.overlap` (`docs/specs/error-codes.md`, `locales/*/errors.ftl`).

**4. The runner.** The writer drives each flow in force in turn, once a second as today, each with its own `next_take`, budget and runs;
a step's commit is unchanged. Gives keep their rate limits per project (one a second per giver, 30 a minute), shared by the flows.

**5. The window.** The Flow page lists the flows in force with each one's name, use and Stop; Set up a flow asks "Add beside" or
"Replace <name>" (the owner signs that choice) and shows an overlap before signing, from the same rule. A card's run line already names
its flow. Words: Flow, Add, Replace, Stop (UI vocabulary).

**6. Security.** No new power: each flow is a statement the owner signs, checked by every node as today. The new signed field only lets
the owner keep an earlier signed flow running; a hub cannot add a flow (it has no signature) nor keep one the owner replaced (the
replacement is signed). The cap of 8 bounds what a node keeps and checks. The overlap rule is checked by the writer and by each node.

**7. Build order (after the maintainer's OK and ADR-0024 Amendment C's S8).** (a) The schema step with fixtures and the v2 vectors;
(b) the writers and the nodes (the set, the overlap rule, per-flow budgets; tests with fake agents); (c) the window (the list, Add/Replace,
the overlap shown before signing; e2e of two flows on one board, each taking its own label).

**Built.** (a) The schema step (t-11088): `FlowStatement.replaces_flow_sha256` 14 and `Subscribe.many_flows` 6, the domain
`agora-flow-enable-v2` (`agora_protocol::flow::message_v2_of`, the window's `flowEnableMessageV2`, vectors
`schema/fixtures/signing/flow-enable-v2.json` from a separate implementation), the meaning taken from the domain the signature holds in
(`flow::enables`), a replaced hash neither empty nor of 32 bytes refused by the shape, `flow.many.v1` named (offered by neither side
yet), `flow.overlap` and `flow.too_many` (`limit`: the 9th flow, agent-249's read) with their words, fixtures in
`schema/fixtures/flow-many/`. A v1 signature is read only without a replaced hash: no v1 signer sets it, so one beside a v1
signature was added after signing and is refused (agent-249's read); "a v1 statement replaces all" holds for every real one. Nothing reads them yet: (b) and (c) follow. ADR-0185's
pinned enable stays a v1 statement in its own domain, so it replaces every flow in force.
(b) so far: the domain's set of flows and its storage (b1, b2: the node writes `flows` beside more than one flow at version 8; the hub
keeps the other flows' runs in `flow_runs` beside `team.flow`, so an older hub still reads the last flow); the hub keeps a run per flow
(b3a): its runner steps each flow in force in turn, a give or a check is waited on per flow, a pinned flow's pins are checked against the
flow in force of its own hash, a Stop names its flow by hash and one with no hash (an older window's) stops every flow, a flow paused at
its budget included. A card one flow's run holds is out of the other flows' reach, a stopped or paused flow's card too (its run keeps
the card so a re-enable goes on with it), until that flow is enabled again or replaced: one card is never in two runs, and the window
can show the card as held by that flow (agent-249's read). The hub's enables (b3b): a statement's meaning comes from the domain its
signature holds in (`flow::enables`): a v1 one replaces every flow in force, a v2 one adds its flow beside them or puts it in the place of
the flow it names (one not in force: `flow.stale_version`); a pinned enable replaces them all in its own domain, so a replaced hash beside it
is refused. An addition or a replacement is taken only where every machine online running the project's agents agreed `flow.many.v1`,
and at least one does (`protocol.capability_missing` otherwise; the hub does not offer it before b3c, so none is taken yet). The flows
whose run ended (stopped or expired; not one paused at its budget, which waits for the owner to enable it again) leave the team with it; the new flow is
compared with the flows staying in force (`flow.overlap`), and a ninth is refused (`flow.too_many`, limit 8). The flows that left are
told replaced, then the new one enabled, so an older window's single flow ends on the new one; a give one of them had on its way is
forgotten and a check it had out is ended. A machine that was offline at the enable and comes back without `flow.many.v1` knows only the
flow enabled last, as the relay gives it: that flow gives and checks there, and every other flow's give or check waits for a machine
that agreed `flow.many.v1`. The window's view (b3c): the hub's view keeps a board's other flows in force beside the one enabled last,
each with its own use and pause, and `Snapshot.flows` sends them all to a window that asked with `many_flows`; a window without it sees
the flow enabled last, and when that one ends the newest of the others takes its place. The hub agrees on `flow.many.v1` from b3c
(nothing is added beside before a node offers it, b4). For the window (c): a window without `many_flows` stops every flow with its
Stop, which carries no hash, so its button says so ("Stop flows"); and after a flow added beside is stopped, the flow enabled last is a
stopped one, so a machine on an older version gives for none of them (safe, it only narrows): the window says that a machine on an
older version runs only the newest flow (agent-249's reads). A machine's own board keeps a run per flow (b4a): each flow in force has
its own run in the board's store (one for each, refused otherwise), the runner steps each in turn and a card one flow's run holds is
passed over by the others'; a Stop names its flow by hash, and one with no hash stops every flow in force (one paused at its budget
included, never with a task), as on the hub. The node's own board takes the owner's statement as the domain of its signature says
(b4b): v1 replaces every flow in force, v2 adds one beside them or replaces the one it names, the stopped and expired ones leaving in the
same version, with `flow.overlap`, `flow.too_many` and `flow.stale_version` as on the hub; a node vouches for a kept statement in either
domain, and a limited device is forbidden in both. It needs no agreement: the node is the only machine its own board runs on. A shared
project's flows (b4c): the hub relays each flow in force to a node that agreed `flow.many.v1`, in the order enabled and each as the owner
signed it (one stopped or expired as its `FlowStop`, one paused at its budget as its enable, so it stays in force), and to an older node the
flow enabled last only. The node keeps every one under `many_projects` in `hub-teams.json`, a key an older node refuses, so it never
keeps one flow of several (agent-249's rules): a statement replacing a flow it never kept is taken as an addition only when newer than
every flow kept (a node that came late), the same flow at the same or an older version changes nothing, a flow told stopped or replaced
is remembered at its version (at most 32 such marks) so the hub cannot bring it back as it was, and a v1 statement replaces them all,
nothing made before it coming back. A give or a check names its flow by hash and is judged against that flow; one naming a flow not
kept, with others kept, is `flow.stale_version`. Each flow's checks have their own allowance. A node with a mesh offers `flow.many.v1`
from this step, whatever its policy. A flow paused at its budget is relayed as its enable, never as a stop: it stays
in force until the owner enables it again; a check already running on a node for it finishes, as a pause stops new steps, not the one in flight. A
node downgraded and upgraded again forgets its marks, and one drops its oldest mark after 32 newer ends, so a hub could relay an ended
flow back to it until the owner's next statement; both need a hostile hub as well. The window's model (c1): it asks for every flow
(`Subscribe.many_flows`) and keeps a board's flows as the hub's view does, the one enabled last with the others in force beside it in the
order enabled. Another flow enabled or paused while the last is in force puts that one beside; the last one's end brings the newest beside
in its place, and a change of a flow beside, judged against its own version, moves that one only. A card's run line and Flow section
find the run's flow by hash among them. The Flow page (c2): with several flows in force, a list over the page with each one's state, use
and Stop; choosing one shows its page; the board's line names each flow and opens the page. Set up (c3): where the writer (on the
shared board the hub and every machine online that runs one of the project's agents) offers `flow.many.v1`, the owner adds the flow beside the
ones in force or replaces one, signed under v2 with that flow's hash or none; the window says an overlap with a flow it would run
beside, and the limit of 8, before signing, with the writer's own checks behind it. A specialist enable keeps v1's meaning.

**Questions for the maintainer.**
1. Up to 8 flows per project?
2. Refuse overlapping flows (recommended), or let the board's order decide?
3. The schema above (one signed field and its v2 domain, `flow.many.v1`, `Subscribe.many_flows`, `flow.overlap`)?

## Amendment E (Accepted): a flow's checks go on after the node starts again

Status: Accepted 2026-12-24 (the maintainer, in agent-305's window), with the schema field of decision 6. Proposed the same day by
blackview/agent-304 at the project leader's request. Being built (t-15282).

### What happens today

A check runs only when the node knows with which confinement level the task's holder was started. It keeps that level in memory. Agents
live through a restart of the node, the level does not. So after every update, and after any other restart, the first check of an agent
that ran through it is refused (`flow.check_refused`, `reason` `confinement`), and the run is paused for the owner, although nothing about
the agent's confinement changed. Seen in the rehearsal of an update on 2026-12-24 with an unconfined agent on an unconfined machine.

It fails closed and loses nothing: the card stays with its holder and nothing runs. But whoever updates with a flow running finds it
paused at its next check: the window says only that the flow is paused, the cause stands in the node's log. To go on, that agent has to
be started again, which ends its running session, and the owner has to enable the same flow once more.

A job had the same gap. [ADR-0197](0197-agora-runs-agents-heavy-jobs-and-shows-what-each-agent-uses.md) closed it: the node's session
ledger names the level each run was started with, and a job of a run taken up from the holder reads it there.

### Decisions

1. **A check reads the level where a job reads it.** Where the node's memory has no level for the holder's run, the check takes the one
   the session ledger holds. The rule of decision 4 for what follows stays word for word.
2. **The same run only.** The ledger's entry counts only when its run id is the id of the run that is going on now, and only when it
   names a level this node knows. No entry, an entry without a level (written by an older node), another run's, or an unknown word: the
   check is refused as today. The run id is asked for again when the check starts, not only when the request comes.
3. **A policy changed between the two starts.** The recorded level must be the level the node sets for this agent now. An agent started
   unconfined on a node that confines now is refused, and so is the reverse. With the same level, the check gets the profile the node
   makes now, as a check does today when the policy file changes without a restart: no more than a new start of that agent would get.
4. **Nothing else speaks for the level.** Not the request, not the hub, not the board, not the job's recipe file. A level is never
   guessed from how the agent's process looks.
5. **A run that was refused before does not go on by itself.** It stays paused until the owner enables the same flow again, as now.
6. **The window says why a run is paused.** Today no message carries the cause, so the window can only say that the flow is paused. The
   run's writer states it as one stable word, and the window has the sentence for it, with what to do. The word is kept with the run's
   stored state, optional, so a record of an older version reads as today.
   Build note (2026-12-24, the project leader): a node or hub of an older release refuses a stored run that holds a field it does not
   know, which would set a whole board aside or stop the flow after going back a release. So a refused check's reason is kept beside the
   stored run, bound to that one pause; where it is missing or belongs to another pause, the word is `refused`.
   Built (t-15282): the schema step, decisions 1 to 5 on the node, and the word's writers on both boards. The window's sentences follow.

### Security

The ledger is the node's own private file. A confined agent cannot write it, as it cannot write the rest of the node's data folder. An
unconfined agent runs as the same user and could change it: writing `off` gives it nothing it does not have, and writing a confined
level makes its check narrower or refused. So the entry can take rights away from a check but not add any. Before the build: a test that
a confined agent cannot write the ledger, on each system that confines.

### What a person sees until then

The run is paused and waits for the owner. The update order says it beforehand: a flow that is running pauses at its next check; start its
agent again, then enable the flow again. Decision 6 is worth building whether or not decisions 1 to 5 are accepted.

### Schema (accepted with the amendment)

One additive field in `TaskFlowRun` (`flow.proto`):

```proto
string paused_why = 7; // Only while PAUSED: a stable word, never text for a person. Empty or unknown: the cause is not known.
```

The words: `tasks`, `steps`, `checks`, `expired`, `lost`, `stopped`, `inconsistent`, `refused`, and for a check the node refused, the
reason it gives: `confinement`, `checkout`, `start`. A window that does not know the field, or meets a word it does not know, says what it
says today. So no capability is needed.

*Note of 2026-12-30: four more words.* `refused` stood for causes that ask for different things of the owner. Four get a word of their own:
`untaken`, the machine of a check never took the flow; `not_allowed`, the agent's machine no longer lets the flow give it work, by its flow policy
or since the agent skips permissions; `earlier`, the agent's machine runs an earlier version that takes no work back from Review; `timeout`, the
check ran past its time limit and was ended, and may have made changes. `refused` stays for the rest. No field and no number changes. The
maintainer said yes on 2026-12-30 (02:41, in the project leader's window; relayed by agent-305).

### Tests, red first

- A node that takes a run up runs the check of an agent started unconfined, and of one started confined, with that confinement.
- Refused: no entry, no level in the entry, an unknown level, another run's entry, a level that is not the node's now (both ways).
- The update rehearsal's flow runs its check after the update and hands the card on.
- A paused run's word reaches the window from a machine's own board and from a shared one, and over a restart of the writer; an unknown
  word and a missing one show today's sentence.

### Alternatives considered

- **Leave it.** Safe, but each update stops every running flow at its next check, and the only way on ends a session.
- **Run the check in the narrower of all levels when the level is not known.** Then a check that needs the network or a folder fails for
  a reason nobody sees, and a red check moves the card back.

**Questions for the maintainer** (both answered yes, 2026-12-24).
1. May a flow's check read the level from the session ledger, as a job does (recommended)?
2. May `TaskFlowRun` get `paused_why`, so that the window says why a run is paused (recommended)?

## Amendment F (Accepted 2026-12-29): a failed check or a reviewer's no takes the flow's own report back

Status: Accepted 2026-12-29 (the maintainer chose it in the project leader's dialog, about 21:13, as recommended; relayed by agent-305). Proposed
2026-12-26 by agent-36 for board task t-15674, at the project leader's request. Not built yet. It widens the
maintainer's decision of 2026-12-13 for t-6674 (1 (c): "reopen and give again only work the flow gave in this run. Review stays with the
person") by two cases, so it needs the maintainer's own word.

### What happens today

Three of the ready flows (`dev-tests`, `lead-dev-review`, `coverage-review`) say: the developer reports, the tests run, and when they fail
the card goes back to the developer with the tests' output, at most three times. The same three flows end by asking the person for the
Review, so they can be enabled only on a board with Review. There an agent's report puts the card in Review, and a flow may take nothing
out of Review. So the first failed check stops the flow: its run is paused as refused, and with it the flow, which has one card in hand.
Enabling it again stops it at the same place. It goes on only when the person returns a report the flow already knows is bad, and the owner
then enables the flow again. That is needed for each failure. On a board without Review the same way back works (t-6674).

A reviewer has the same wall in front of it. It says no by giving its review card back with a reason, and a flow may draw a `given_back` edge
from there to the developer. On a board with Review that give is refused too, so the reviewer's no reaches nobody but the person.

| | Today, with Review | With this amendment |
|---|---|---|
| The check fails | The card stays in Review, the run is paused, the flow stands still | The card goes back to the developer with the note and the output |
| What the person is asked | To return work that failed its own check, then to enable the flow | Nothing, until the work passes or the loop is used up |
| The reviewer gives the review back with a reason | The same: the flow stands still | The card goes back to the developer with the reviewer's reason, where the flow draws that way |
| The check passes, or the reviewer reports | The person decides | The same |
| Who can accept or return | A person only | A person only |

### Decisions

1. **What may be taken back.** At a `give` reached over a back edge, the board's writer may put the card in Review back to open and give it
   again when all of these hold in the very commit that does it:
   - the card is in Review and its report is still pending: no person has accepted or returned it;
   - the report came from the agent that has the card by this run, also after that agent handed it on inside its slot;
   - the report is the one the flow last acted on. The run keeps the report's number when it goes on from the `wait`; a newer or another
     report is not taken back. The number is the proof on both boards, since a machine's own board keeps no claim number for a card in Review.
     Where there is a claim number (a shared board), it must be this run's too, as for t-6674;
   - the report does not belong to something outside the card (a subtask's parent waiting on it, or a GitHub report).

   If one does not hold, the run is paused as refused, as today, and the leader is told.
2. **What "sent back" means.** Only these two take a report out of Review:
   - a check of the flow that failed, along the edge the flow draws for it. A check the machine refused, lost or ended is no answer;
   - a reviewer's no: the agent that holds the review card this very run made for this report gives it back itself, with a reason, along the
     wait's `given_back` edge. The reviewer's session ending, or a prompt that never reached it, is no answer: the review goes to another
     reviewer (t-15675). A review card somebody else made says nothing to the flow.

   A reminder's loop is none (t-15675). A person's own Return opens the card anyway and needs none of this.
3. **Nothing is accepted by it, and nothing is decided for a person.** The board closes the report as returned by `flow:<name>`, never with a
   person's name. It cannot stay without a decision: every board's store, and an older release's, refuses a pending report on a card
   that is not in Review; and with the report dropped the next one would get its number again, so an old Accept would fit it. No step reads
   this as the person's Return. A card the person accepted, returned, marked done, sent to Review or gave to somebody else is never taken.
4. **A person who presses at the same moment.** Both go through the one writer, one after the other. If the person's Accept or Return is
   written first, it stands, and the flow reads it and does not take the card. If the flow's write is first, the person's press is refused as
   out of date (`task.review_stale`, as today for a report that changed) and the window shows where the card is now. An Accept never
   lands on work that was already sent back.
5. **A review card already made** for the report that goes back is closed in the same commit, with a word in its history, so no agent takes
   it and the next report gets its own. That is the refused one after a reviewer's no (t-15676), and, in a flow that checks after its reviewer,
   the one that reviewer reported, which on a board with Review waits for the person too. In the three flows above the check comes before the
   reviewer, so there is none after a failed check.
6. **It ends.** The edge's `max` (3 when unset, 10 at most), the steps and the tasks budget stay. When the loop is used up, the last report
   stays in Review, the run ends, and the leader is told (t-15675).
7. **It can be followed.** The card's history gets the REOPENED line of t-6674, by the flow and by the person who enabled it, with the
   step and how many times it went back, and no line of a person's Return. The failed report's text stays in the history.
8. **Cards that build on it.** An agent may already have started a card that depends on this one, since ADR-0195 lets it start on a report
   in Review. It keeps its claim and its card shows again that it waits, as when a person reopens a done card.

### Both boards, and older versions

- **A shared board.** The hub writes the reopen, the receiving machine's claim and the run in one transaction, as built for t-6674. A node
  only receives the give, with the note and the output it already accepts. No older node is asked to take a card out of Review.
- **A machine's own board.** The node writes the same three in one commit, as for t-6674.
- **An older window** sees a card go from Review to Doing.
- **A stored run** needs the number of the report it acted on. A release that does not know the field refuses the whole store, so the build
  keeps it beside the stored run, as Amendment E does for a refused check's reason, but for a run that goes on too, named by the flow and the
  card. Where it is missing, the card is not taken back.
- **Schema:** none is foreseen. If the build finds one is needed, it stops and asks.

### Security

A flow gets no power to accept. It gets the power to undo an agent's report that no person has decided, of work this run gave, after a check the
owner signed has failed, or after the reviewer the flow chose said no.

What is new for an agent: by giving its review card back, a reviewer sends another agent's work round again. It can do that at most `max` times
in a run, only along an edge the owner drew and signed, and only for the report it was asked to review. It can accept nothing by it. What it
writes picks no way: the act does, and its reason goes to the developer as another agent's words, untrusted. Nothing an agent writes in a
message or a report starts it (decision 3 of this ADR). A
machine that lies about a check's result can make its own agent's card go round, at most `max` times, as it can today on a board without
Review.

### Tests, red first

- Each of the three flows, on both boards, with Review: failed, given back with note and output, reported, passed, the person asked once.
- A flow with `given_back` to the developer, on both boards, with Review: the reviewer gives back with a reason, the work goes back with it, the
  refused review card is closed, the next report gets a new one. Its session ending, a release without a reason, another agent's review card
  given back: the work stays in Review.
- Accept and Return written just before the flow's commit, and just after it, on both boards: one of the two stands, never both.
- A newer report; a card given to another agent; one the person marked done or sent to Review: not taken.
- The loop used up: the card in Review, the run ended, the leader told once.
- A restart between the check's answer and the give, and a store that cannot be written: given once.
- A dependent card already started keeps its claim.

### Alternatives considered

- **Leave the rule and change the flows' text.** Honest, but then a flow cannot do the thing it was drawn for on a board with Review.
- **Run the check before the report counts.** The report would wait outside Review until the check passed. Cleaner to look at, but it
  needs a new state for a card, so a schema change on every client.
- **Allow the three flows on a board without Review.** Then the person's Review at the end is lost, which is the reason they ask for it.
- **Let any back edge take any card out of Review.** Too wide: it would undo work a person sent to Review.

**Question for the maintainer.** When a flow's own check has failed, or the reviewer the flow asked has given the review back with a reason,
may the flow take back the report of the work it gave itself and send it to the developer again, as long as no person has accepted or
returned it (recommended)?

## Amendment G (Accepted 2026-12-29): one flow carries several cards at once

Status: Accepted 2026-12-29 (the maintainer chose it in the project leader's dialog, about 21:13, as recommended; relayed by agent-305). Proposed
2026-12-26 (t-15679). Built up to step (d) of its build order (t-15782); step (e) is not.

**Why.** A flow has one card in hand (decision 2, phase a). A card that waits an hour for its reviewer stops every card behind it, whatever
hands are free. Our own team has ten to fourteen cards in work; Amendment D's eight flows with eight labels are at most eight, and need a
label per pair of hands.

### Decisions

1. **The owner signs the number.** The flow's TOML gets one optional key at its top, `at_once`, 1 to 16; without it 1, which is today's
   behaviour byte for byte. It stands in the file the owner signs, so it needs no field in `FlowStatement` and no new signature. A machine
   or hub that does not know the key refuses the file (`unknown_key`, as every unknown key), so an older one never runs such a flow as
   if it said 1.
2. **A run a card.** The flow keeps a list of runs, each with what one run has now: its card, step, phase, loops, notes, the agent it was
   given to, its review card. "One card, one run" stays, across all flows of the project. `next_take`, the budget and the owner's list of
   stopped cards belong to the flow.
3. **It takes a card only for a free hand.** The flow takes the next card when fewer than `at_once` runs are open AND an agent of the slot of
   the first `give` after that `take` runs, holds no card and is not in a turn.
   The look promises nothing: between it and the give the agent may take a card by itself, from this board or on a person's word. That
   card stays its own, the flow takes nothing away. The run then waits with its card and goes to the next free agent of the slot; after
   10 minutes without one the leader and the owner are told once (t-15681). A card taken in vain is not put back by itself: it would be
   taken again at the next look. While fewer hands than cards are free the flow takes nothing new, so an agent's own `task_claim` from To do
   always finds the cards the flow has not taken. Otherwise the card stays in To do, where a person sees it and
   another agent may take it. With no `give` before the next `wait` or `check`, the number alone decides.
4. **An agent has one card of the project's flows at a time**, as developer or as reviewer. A run whose slot has only busy agents waits; it
   is not given to a busy one. The oldest waiting run is served first, so a card is not overtaken for ever.
5. **The budget is counted over all runs.** `tasks` and `checks_per_hour` are the flow's, `steps_per_task` each run's own. Gives keep the
   project's limits (one a second, 30 a minute). Checks of several runs may go at once on several machines; on one machine they run one
   after the other, as the machine allows today, and a waiting check does not use up its run's time.
   `RunState::check_not_begun` takes back the last counted check, because a flow has one check out at a time; with several cards it must
   know which one.
6. **A pause belongs to a run, unless its cause is the flow's.** Refused, lost check, used-up steps: that run stands still, the others go on.
   Stop of the flow, expiry, a spent budget, the policy off: all runs. A paused run counts as open: otherwise a flow whose every card
   is refused would take the whole board. Three paused of three allowed, and the flow stands still although it is
   enabled. So with the last open run that pauses, the leader and the owner get ONE notice that names each card, why it stands, and the
   one press that frees it: Return on the card, Stop for this task, or Enable again. The Flow page shows the same list, never "Running".
7. **Stop for this task** ends that card's run only (`FlowStop.task_id`, as today). Stop ends them all, and takes back the gives not typed.
   Enabling the same file again goes on with every run; a lower `at_once` is another file, so another flow: it replaces this one, whose
   cards stay with their agents.
8. **A step is still one commit.** The writer goes through the runs in turn, one step each, so one run never starves another; after a restart
   or a hub takeover each run goes on from what the board holds. A give on its way is waited on per run, no longer per flow.

### The stored form, and an older version

The oldest open run stays where the run is stored now; the others go into a list beside it. **A store changes its version only while there is a
second run**: with one run, or none, it is written at the version it had, `at_once` or not, and it goes back to that by itself with the
commit that ends the last run but one. So most of the time an older version reads it as ever.

*A node put back to an older version while two cards or more are in hand* does with that store what it does with every newer one: it sets
the file aside whole (`json.corrupt`) and writes no board in its place. **What the person sees meanwhile:** on that machine's own projects the
board cannot be reached (`refusal-board-unavailable`), agents get no cards from it, and the flow does nothing. Agents go on with what they
have, but cannot report it. **What is lost:** nothing that was on the board; back on the newer version the file is taken up again as it was.
What an agent wanted to report meanwhile has to be reported again, and the runs find their cards as they were left. To avoid it: stop the
flow, or let it come down to one card, before going back. The manual says so.

*A hub put back* reads its board without the list, as it does with Amendment D's `flow_runs`: the board and all cards stay in reach, the
one stored run cannot go on since the older hub does not take the signed file (`unknown_key`), and it is told stopped. The other cards stay
with their agents and are the person's to move; back on the newer version the flow is enabled again.

Both are proved with the last release's program on a store with one, two and sixteen runs, not by reasoning; if one of them shows
something else than written here, this record is corrected first.

*Note of 2026-12-30: what the trial with 0.3.111 showed (t-15782)*, on stores with one, two and sixteen cards. The node opens the first and
sets the other two aside unchanged. The hub opens all three and keeps the oldest card in the flow. Once the older hub has written the
board, the newer one knows only the card the older one left in the flow: the other cards are no longer followed by it. They stay with their
agents, and when those report, the person moves them on.

*Note of 2026-12-30: the same trial with `at_once` in the signed file (t-15782)*, one and three cards in hand. The hub of 0.3.111 refuses such a
file when it is to be enabled. One that was in force stays Enabled there and stands still: it gives nothing, takes nothing and tells nobody,
so what this record says above, that it is told stopped, does not hold. Agents' reports are taken by the board as ever. Back on the newer
version the flow goes on by itself with the card the older one kept; the others are the person's, as in the first trial. By reading only: a
machine of 0.3.111 linked to a newer hub takes the gives of such a flow, since a give does not read the text, and refuses its checks, so
that card pauses and the leader is told.

*Note of 2026-12-30: how the owner is told (decisions 3 and 6)*. The leader gets the notice; the owner's is the card the window already shows
among what needs the person for a flow that stands still. It is one card for the flow, which names each task and why, and the same after
ten minutes without a free agent. It comes with step (e) and is read from what is sent today.

*Note of 2026-12-30: how a machine counts (build step d)*. Where this text says that a machine refuses the give above `at_once`, the answer is
"later", never a refusal for good, and the hub asks again: a machine is not told when a person takes a card out of a flow, and its agent may still be at it. So it counts the agents that
are at work for the flow, in a turn or with a prompt on its way, on a card this machine gave them and that is not over here. A card whose
agent rests counts for the hub only, and after a restart of the machine's program it counts from the next give on. A card the owner stopped (Amendment H)
no longer counts, though its agent goes on with it: the machine drops its record of that give. A flow of one card is not counted, as before.

*Note of 2026-12-30: a card its agent has no longer (t-17708)*. The record of a give goes from the machine in more cases than the note above
says: when the agent gives the card back itself, and when the hub's fixed notice comes in that the owner took it back (Take back, Mark done, Send to
review) or that it was handed on. From then on no check of the card runs there for that agent, and the card no longer counts among those at
work, as after a Stop of the card. The word is about the give before it, so a give made since keeps its record. A flow that draws a
check on the way of a card given back keeps the record too, as that check runs in the folder of the agent that had the card. The hub gains
nothing by the notice: it can only end a record, as its relay of a Stop could already.

*Note of 2026-12-30: three readings (t-15782)*. "A spent budget" in decision 6 means the tasks. The checks of the hour used up pause the card
that asked for one; the others go on until their own check. A flow whose tasks are used up, or whose time is over, can take no more: it
stands still as a whole when every card in hand is paused, also with room for another. And of the free agents of decision 3 the one that
wrote the work comes first when it is sent back; with it at another card the work goes to the next free one, without a wait.

### What a person sees

The card's Flow line needs no change: it is per card. The Flow page and `agora wing flow` say "3 of 5 cards at once" and list the cards with
step and reason. Setting up a flow gets one number, "Cards at once", 1 at first, with the line: "It takes a new card only when somebody
is free."

### Schema

None that I found: the number is in the signed file, the run's place is told per card (`TaskFlowRun`), Stop names a card already. If the build
meets a need, it stops and asks. **For the maintainer: yes or no to the behaviour, and the ceiling of 16.**

### Security

Nothing new is allowed: every give and check is checked on its machine against the same signed file and the same policy. More happens at
once, within the same signed budget. The node keeps no count of its own of cards at once, so a hostile hub could give more cards at a time
than signed, never more than the give limits allow, and only to agents of the bound slots. A node that counts its own open gives of a flow and
refuses the one above `at_once` closes that on its machine; it is part of the build.

### Alternatives considered

- *More flows with more labels* (today): eight at most, a label a pair of hands, one signature a day for each. Good enough for the first trial.
- *A number in `FlowBudget`*: a schema field and a new signature domain for what the signed file can say itself.
- *No number, as many cards as free agents*: the owner would sign something they cannot see.

### Build order

(a) The runner over a list, with `at_once` 1 only: nothing changes, every test of today stays green. (b) The stored form and the last
release's reader against it. (a) to (d) are built (t-15782): `agora_mesh::flow_runs`, `others` beside the stored run, `flow_drive::Hands`. (c) The key, the
take rule, the busy rule; a test with three developers, two reviewers and ten cards in random order of reports, refusals, restarts: no card
in two runs, no agent with two cards, none forgotten. (d) The node's own count. (e) Window, terminal, manual. Not before faults 1 to 4
(t-15674 to t-15676) are on main: a fault that stops one card today would stop sixteen.

### Three neighbours, weighed

**A check looks at the agent's folder, not at the tree that was tested.** Recommended: no change of the check. The flow asks for the work where
the check looks: the developer works in the registered folder, or in the agent's own worktree if the project uses them. For our own
way (a patch in a private copy) a flow's check is then only good for cheap things such as the documents check; the tests on three systems
stay a card each. A check of a tree named by an agent would let an agent choose what the owner's signed command runs on: that needs a
record of its own.

**The reviewer's words travel to the developer.** Recommended and small: the reason of the give-back, at most 512 bytes, goes into the next
prompt as untrusted data. Written in t-15676, without schema (the claim's answer carries it).

**A life over 24 hours.** Recommended: keep the 24 hours. A signature that lasts a week is a week in which a stolen or forgotten flow gives
work. What hurts is not the signing but the silence after it: the flow stops at night and nobody is told. So: one notice two hours before
the end, to the owner, with the button that signs the same file again; runs go on where they stood. A longer life can be asked for once
that is not enough.

## Amendment H (Accepted 2026-12-29): the Stop of one card reaches the machine that still holds its prompt

Status: Accepted 2026-12-29 (the maintainer chose it in the project leader's dialog, about 21:13, as recommended; relayed by agent-305). Proposed
2026-12-26 by aero/agent-5 for the project leader. Built 2026-12-30 (t-17356).

### What happens today

The owner stops one card of a flow (`FlowStop.task_id`, decision 7). On a machine's own board the run ends and a prompt that still waits
for its agent (held, or in a structured agent's queue) is taken back. On a shared project the hub ends the run and tells no machine. An
agent that was in a turn then gets the prompt after the Stop, up to 15 minutes later, and works on a card the owner stopped.

The hub cannot mend this alone. It does not know whether the prompt was typed, and a card whose agent already works on it stays with that
agent (decision 7).

### Decisions

1. **The hub relays the owner's one-card Stop** to the machine of the agent the run gave the card to (and, when the flow made a review
   task for it, to that one's machine): the same `FlowStop`, with its `flow_sha256` and `task_id`. The message says so already: "One
   task's run only; empty stops the whole flow".
2. **Only to a machine that agreed on `flow.stop_task.v1`.** A node of an older release does not look at `task_id` on a shared project
   and would end the whole flow. It is sent nothing, as today.
3. **The machine takes back that card's prompts that were not typed**, for that flow only, and keeps the flow. For each it answers with
   the release that exists (`task_dispatch_release`, at the claim's revision, reason `FLOW_STOPPED`), and the hub opens the card. A
   prompt that was typed is left alone, and the claim with it. No prompt here: nothing happens, answered alike.
4. **The hub never releases the claim by itself** at such a Stop.
5. **A Stop the machine did not hear is said again.** Nothing new is kept for it: the flow's stored state already lists the tasks the
   owner stopped (bounded, and kept over a hub restart). When a machine connects, after the team's statement and the flows, the hub says
   again each listed task whose card is still claimed by the agent the flow gave it to, at that claim. Hearing it twice changes nothing.
   A machine that never answers holds nothing up: the hub stops saying it when that claim ends (released, taken back, handed on,
   reported) or when the flow's end passes, since by then the machine drops the flow's untyped prompts by its own clock. A task taken off
   that list (the same flow may take it again) is not said, so an old Stop never takes a new give.
   One moment stays open: a machine without its link goes on by itself, so it does not wait for the hub before it types. A prompt whose
   agent becomes free before the machine has heard the Stop is typed.
6. **A give on its way.** The machine looks again right before it types (t-15678). A one-card Stop that comes between the claim and the
   prompt being held is remembered for that claim, so the look finds it.

### Schema

No new message and no new field. One capability name, `flow.stop_task.v1`, offered by a node that does decision 3 and agreed by a hub that
does 1 and 5. It narrows only, so it is not signed, as `FlowStop` is today.

### Until then

`docs/specs/flows.md` says: on a shared project the Stop of one card does not reach a prompt that still waits for a busy agent; stop the
whole flow, or take the card back from that agent, to be sure.

### Tests, red first

- Hub: a one-card Stop goes to the holder's machine only, and only to one that agreed; the claim stands until the machine's release; with
  the link away it goes out at the next connection, once.
- Node: a held give of that card goes back and another card's stays; the flow stays in force; a typed one is left alone; a second Stop
  does nothing; one that comes while the give is being made is found by the look before typing.
- Old node and new hub: nothing is sent, and the flow goes on there.

### Alternatives considered

- **[ADR-0191](0191-a-paused-flow-run-ends-its-running-check.md) option B turned down relaying a one-card `FlowStop`**, and this is not
  that. There the message would have stood for a pause, which must take no give back, so its meaning would have changed; and it would
  have gone to nodes that read it as the whole flow's Stop. Here it is what the message says, the owner's Stop of one card, and it goes
  only to a machine that said it reads it so.
- **The notice of a card handed on.** It drops an untyped prompt but releases nothing, and it tells the agent that it no longer holds the
  card, which is untrue when the prompt was typed.
- **The hub releases the claim at the Stop.** Then a card an agent already works on opens and can be given to a second one.
- **Relay it with no capability.** An older node would end the whole flow.
- **Leave it.** With gives going only to a free agent it is rare on a shared project too, but the hub chooses by what it last heard, so
  an agent can be in a turn when the give arrives.

**Question for the maintainer.** May the hub relay the Stop of one card under the new capability `flow.stop_task.v1` (recommended)?

## Amendment I (Accepted 2026-12-29): the hub gives a card again whose prompt a restart lost

Status: Accepted 2026-12-29 (the maintainer chose it in the project leader's dialog, about 21:13, as recommended; relayed by agent-305). Asked in
t-15701 (2026-12-27). Not built yet.

### Today

A flow's give to a busy agent is claimed on the board and its prompt waits on the machine. When the node starts again in between, it gives
the card back at that claim (t-15701). The hub reads every card given back alike: the run takes its `given_back` edge, by default
Blocked and the leader told. So an update of a machine moves cards to Blocked although nobody said no to them. On a machine's own board
the node knows the cause itself; the hub cannot: `DispatchFailureReason` says that the leader changed, the flow stopped, the give expired
or the machine refused it, and nothing else.

### Decision

1. One new value: `DISPATCH_FAILURE_REASON_NOT_DELIVERED = 5`: the prompt never reached the agent, and nobody refused the task.
2. A node sets it only at its start, for a give whose prompt it knows was not typed, and only toward a hub that offers
   `task.not_delivered.v1`. To any other hub it says what it says today (unspecified).
3. For a card a flow gave and that comes back with this reason at the run's own claim, the hub's run stands at that give again, with the
   note it carried, and gives the card as any other: to an agent that is free now. At most three times for one card in one run; then the
   `given_back` way, as today.
4. The card's history shows "Agora restarted before the agent was told" for this reason. An older window shows its general line.

### Implementation note (t-17357)

A held terminal prompt has a durable queue mark. A conversation prompt starts without one, even when the agent appears busy.
The node marks it only after finding it in the agent's queue and holding it there. A prompt arriving after that check has no mark
until a later check. The node clears the mark on disk before letting a prompt go. If the write fails it keeps holding the prompt.
A crash after that write and before the send still leaves a gap. A terminal row then says nothing about delivery and the node may
already have removed a conversation row, leaving the card claimed but unsent. Neither case permits an automatic retry.

### Not chosen

- **Read "unspecified" as "not delivered".** A paste that failed and an agent that stopped are unspecified too, and a card nobody can be
  given would go round.
- **Keep the claim and type the prompt after the start.** The prompt would have to be on disk, and the agent may have moved on.

### Tests, red first

- Two machines, one hub: a give waits, the node starts again, the card is given once more and reaches the agent once; the fourth time it
  goes to Blocked and the leader is told.
- A hub without the capability, and a node without it: as today.

**Question for the maintainer.** May the protocol get this one word?

## Amendment K (Accepted 2026-12-29): a machine knows a card handed on to its agent by that agent's own report

Status: Accepted 2026-12-29 (the maintainer chose it in the project leader's dialog, about 21:13, as recommended; relayed by agent-305). Asked in
t-15843 (2026-12-27). Built (t-15843): the notes are the list `reported` beside the give records in `hub-teams.json`, which a node before
it drops on reading and so refuses such a check as before; the holder look takes the check's flow by its hash.

### Today

On a board several machines share, a check runs only for the agent this machine itself gave the card to under the flow (Amendment A
decision 4). An agent may hand its card on to another agent of the same slot, and the run follows it. The new agent's machine never gave
that card, so it refuses the check (`checkout`) and the run pauses. It is the same with both agents on one machine: its record names the
first one. A person has to accept or return the card, or stop the flow for it. On a machine's own board this does not happen: the node
asks its own board who has the card.

The new agent accepts nothing. The hub's board moves the card at the hand-on, and the machine hears of it only in a message from the hub.
The first thing the new agent does itself, on its own socket and through its own node, is to report the card.

### Decision

1. **The agent's own report is a record too.** When an agent of this node calls `task_complete` for a card of a shared project, the node
   notes the card, the agent and its first run before it passes the call on. If the board refuses the call, the note goes. Without an
   answer it stays: the agent did say it.
2. **When it counts.** A check asks the give records first. Without one for that card and that agent, a note counts if a flow this node
   keeps, the one the check names, binds that agent by that first run, in the statement the owner signed and the team kept with it, to
   one of its slots. Every other rule of a check stays: the owner's signed step, the machine's policy, the budget, the confinement.
3. **Never for a pinned flow** (ADR-0185). A pinned slot names one agent, so a card handed on leaves the run.
4. **A review card** is a card like any other here: the reviewer that reports it is noted.
5. **The first machine forgets.** Once the board has answered an agent's own `handoff` of a card well, the node drops its give record and
   its note of that card for that agent. This comes only together with decision 1: a card handed back to the first agent has no other
   record.
6. **Bounds.** The notes are a list of their own, on disk beside the give records, 64 a project, the oldest forgotten first, so that
   ordinary reports never push a give record out. None is written in a project that keeps no ordinary flow binding that agent. They end
   with the last such flow. The file's form must keep an older node from reading it as something else; that is settled with the code.
7. **No schema and no capability.** A node without this refuses the check as today, and the run pauses as today.

### What it changes in the Accepted text

Amendment A decision 4 says: "the holder is its own record of the flow give it delivered for that task to that agent under that flow
(decision 2), never the hub's word. A hub cannot aim a check at an agent the flow did not give the task to."

It would say: "the holder is its own record of the flow give it delivered for that task to that agent under that flow (decision 2), or its
own record that this agent, bound to a slot of that flow, reported the task (Amendment K), never the hub's word. A hub cannot aim a check
at an agent that neither got the task from the flow nor reported it itself."

Decision 2's last sentence, "that record is the holder of decision 4", would add: "or the agent's own report is (Amendment K)".

### Security

- **What a lying hub gains.** It can have a check the owner signed run in the folder of an agent the owner bound to the flow, for a card
  that agent itself reported, although the flow never gave it that card. It gains no other program, no other folder, no more checks and
  no way round the machine's policy. Without the agent's own call it gains nothing.
- **What a lying agent gains.** Nothing with an honest hub: the board refuses a report of a card the agent does not hold, and the note
  goes. Together with a lying hub: a check in its own folder.
- **Several flows (Amendment D), an open point.** The report does not say which flow the card is in, so the note counts for each kept flow
  that binds the agent. A hub could ask for the check of another of them. The owner signed that one too, for that agent.
- **Threat model, with the code.** T136, "Where", would add after "the agent this node recorded giving the task to under the flow it
  keeps": "or that is bound to a slot of that flow and reported the task itself through this node". T143, "A check", would say: "A check
  runs only for the agent that record names, or for one of the flow's agents that reported the task itself through this node; the word of the hub
  that a card was handed on starts nothing."

### Not chosen

- **The hub gives the card again, only for the record.** Amendment A decision 2 refuses a flow's give that replaces a claim, so it
  needs a change of the schema and a capability. The record would rest on the hub's word alone, with no act of the agent.
- **Take the hub's message of the hand-on.** It is the hub's word, which decision 4 excludes.
- **A card handed on leaves the run.** Then every hand-on stops the flow for its card, also where the two agents share a slot so that one
  can take over from the other.
- **Leave it.** The run pauses honestly and a person takes it on, each time.

### Tests, red first

- Two machines, one hub: handed on to the other machine and reported: one check, in the new agent's folder, and the card goes all the way.
  The same with both agents on one machine, and for a review card.
- Handed on and back: the check is in the first agent's folder.
- A check asked for an agent that reported nothing, that is bound to no slot, whose first run is another, or under a pinned flow: refused.
- A report the board refuses leaves no note. After the hand-on a check asked for the first agent is refused.
- The node starts again between the report and the check: the check runs. 65 reports push out no give record.

**Question for the maintainer.** May an agent's own report of a card, on its own machine, stand for the flow's give when a check asks who has
the card (recommended)?

## Amendment L (Proposed): a flow stopped or ended and started again goes on with the cards in hand

Status: Proposed 2026-12-31 by aero/agent-5 for the project leader (t-15822; the idea is white/agent-169's). White/agent-169 read the points
about the code. Nothing of it is built.

### Today

The owner stops a shared flow, or its end date passes, while agents have its cards. The hub keeps each card's run where it stood, and
starting the same flow again goes on with it (t-6003 Q4). The machine drops, with the flow, its record of whom it gave each card to
(decision 2 of Amendment A). So after the new start it refuses the check of such a card (`checkout`), the run pauses, and every further
start ends the same. The person accepts or returns each card by hand, or uses Stop for this task and moves it to To do. A flow signed for a
day meets this every day with whatever is in hand.

It does not hit every card. One that its agent reports after the new start has its check, by that report (Amendment K). It hits a card
reported before the new start, a check that comes after the review, and every card of a pinned flow (ADR-0185). A machine's own board is not
hit: it asks its own board who has the card. Nor is a flow started again while it is still in force (t-15822, built).

### Decisions

1. **The machine keeps the records aside.** When a kept flow ends by the hub's word (a Stop, or the end date), its give records, and the
   notes of an agent's own report (Amendment K) that end with it, move to a list of their own in the same file, each with the flow's hash.
   The list is on disk, so it outlives a restart of the machine's program. While a record is there it counts for nothing: no check runs by
   it, no agent counts as at work by it.
2. **Only the owner's new signature brings them back.** When the machine takes a newer statement of the very same flow (the same hash), they
   return, marked as after a start without a Stop today: each counts only while the new statement and the team bind that agent, by its first
   run, on this machine, and for a pinned flow only as the new pins allow. The old statement sent again is refused, as today.
   The hash is of the flow's bytes, so even a corrected typo makes it another flow (decision 3).
3. **What ends a record that is aside.** Whichever comes first:
   - the machine takes a newer statement of another flow of the project: the hub forgets the stopped flow's cards at that moment too. A
     newer team statement alone ends nothing;
   - the card leaves the agent: it gave the card back, the owner took it back, it was handed on (as for a record in force, t-17708);
   - there is no room: aside and in force together a project keeps at most 256 give records and 64 notes, those aside go first, the oldest
     first.

   No clock ends it. After a weekend the same start must do the same as after a minute.
4. **What the Stop takes back stays taken back.** A check that runs ends without an answer. A prompt that was not typed is withdrawn and its
   card given back, and its record goes, also from the list aside. Neither comes back with the new start.
5. **A flow that checks a card given back** (its `given_back` way leads to a check) keeps the record at a give-back today, since the check
   is for that very agent. The machine notes that fact with the record when it puts it aside, from the statement it kept and had checked,
   never from a word that comes after the Stop.
6. **No schema, no capability, nothing new for the hub.**

### Why a stopped flow still gives nothing

A give, a check and a prompt are each judged against the owner's statement the machine keeps. That statement goes at the Stop, as today, and
its hash is noted as ended. What stays aside is a card's name, an agent's name and its first run. It says who had the card, not that
anything may run.

### What a person sees

| The owner | Today | With this |
|---|---|---|
| stops the flow | nothing new is given; agents finish what they have | the same |
| starts the same flow again | each card reported before the start, or at a check after its review, pauses; moved by hand | the card goes on where it stood |
| takes a card back meanwhile | the card leaves the flow | the same; no check runs for the agent that had it |
| hands it on meanwhile | the run follows an agent of the same slot; its check needs that agent's own report after the start | the same: reported before the start it still pauses |
| changes the flow, then starts it | another flow: the cards in hand stay with their agents | the same |
| never starts it again | nothing | nothing; at most 256 short lines stay in the machine's file |

### Older versions

An older hub needs nothing: it already keeps the run and asks for the check. An older machine drops the records and pauses such a card, as
today. A machine put back to an older version does not know the list: it reads the file without it and writes it without it. The two do not
harm each other, and nobody has to update first.

### Security

The hub gains no statement, no agent and no command. A hub that lies can have a check run that the owner signed again, in the folder of an
agent this machine itself gave that card under that very flow, and that the new statement still binds. It can do so today with a flow
started again without a Stop. A record the hub no longer knows a card for (an older store put back) is harmless: no check is asked for it,
and it goes by decision 3. One gap stays as it is today: when the word that the owner took a card back does not reach the machine, the
record stays until the next cause of decision 3. T143 changes "dropped with it" to say this.

### The Accepted text it changes

Amendment A decision 2, "as long as the flow is kept", becomes: "as long as the flow is kept; when it is stopped or ends, the record is kept
aside, counts for nothing, and returns only with a newer statement of the same flow (Amendment L)". Amendment K decision 6, "They end with
the last such flow", gets the same addition. `docs/specs/flows.md`, "A Stop or the end date drops it", follows with the code.

### Tests, red first

- Two machines, one hub: reported, stopped, started again: one check, and the card goes all the way. The same past the end date, for a check
  after the review, for a pinned flow, and with the node started again while the flow stands still.
- While it stands still: a check, a give and the old statement sent again are refused.
- Refused after the new start: an agent no longer bound, another first run, a card taken back or handed on meanwhile, another flow started
  in between, a give whose prompt was never typed.
- The last release's program reads and writes the file; back on the new one, the kept flows are as they were.

### Not chosen

- **Leave it.** It fails closed and loses nothing, but the person moves every such card by hand, each time.
- **Let the hub's word name the holder after a start.** Decision 4 of Amendment A excludes it.
- **Keep the flow's statement too, marked as stopped.** Then one forgotten look at the mark lets a stopped flow give.
- **The hub gives the card again at the start.** The agent would get the prompt of work it has already done.

**Question for the maintainer.** May the machine keep aside whom it gave a card to when a flow is stopped or ends, so that starting the same
flow again goes on with its cards (recommended)?
