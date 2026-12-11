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
