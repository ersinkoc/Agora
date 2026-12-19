# 0191. A paused flow run ends its running check
Status: Accepted, option A (2026-12-19)
Date: 2026-12-18
Task: t-10412 (part 2)

Proposed by blackview/agent-248 for the project leader (agent-224). **Accepted, option A, 2026-12-19:** the maintainer said
"önerilerine evet" to the leader's list (about 10:30, relayed by agent-224, Mesh message `m-1797643264472509`), which gave option A
and the schema OK it needs (AGENTS.md): a new `FlowCheckEnd` request behind `flow.check_end.v1`. Built by agent-279, the schema step
first; agent-249 reads.

Builds on [ADR-0169](0169-flows-how-a-projects-work-moves.md) (flows; decision 4, a check runs on the task
holder's machine; Amendment A, the hub writes a shared project's board and pauses a run whose pins are stale) and
[ADR-0185](0185-specialist-roles.md) (a pinned flow's pins decide whether a run goes on).

## Context

For a shared project the hub is the writer. It asks the task holder's machine to run a check (`FlowCheckRun`) and counts it lost after
the check's time plus a margin. Since t-10412 part 1 (0eb333fdd) the node also ends a running check when the task's holder stops
holding it: the agent restarted into a new run or exited (`Sources::holds`, polled by the check's own watcher).

One case stays invisible to the node. When the owner clears or edits a pin in Team **with no restart**, the hub pauses the run
(`pause_pinned`) and tells the node nothing: the pinned agent still runs, so `holds` is still true, and the check runs to its end (up to
its own time limit, at most the flow's `timeout_s`). The hub already drops its late answer ("a check's answer no run waits on, dropped"),
so what remains is work and a process tree that nobody wants, on a machine that was not told.

What is lost is bounded: the check was already counted in the hour's budget, the answer is dropped, the child is ended at its time
limit. The cost is the check's CPU and, for a check that changes files in the agent's checkout, an effect after the owner paused the
run.

## Decision (recommended: A)

### A. A new request, `FlowCheckEnd`, from the writer to the machine that runs the check

```proto
// ADR-0191: the writer no longer waits for a check it asked a machine to run (the run paused, was stopped or replaced): end it.
message FlowCheckEnd {
  string project_id = 1;
  bytes flow_sha256 = 2;   // Exactly 32 bytes: the flow in force.
  bytes run_id = 3;        // The FlowCheckRun's `run_id` (exactly its bytes).
}
```

- A `CommandRequest.flow_check_end` (a field number the maintainer or the schema steward picks, free at the time of the step), answered
  `CommandOk` with no body. It is `Not signed: it only narrows`, as `FlowStop`.
- **Capability `flow.check_end.v1`**, offered by a node that has it. The hub sends the request only to a machine that agreed it; to any
  other the behaviour is today's (the check runs to its end and its answer is dropped). So an older node is never sent an unknown
  command and a newer node with an older hub simply never hears one.
- The node ends exactly the running check with that `run_id` for that project and flow (a new `FlowChecks::end_run`: the same
  process-group kill as `end`, the same "answers nothing" end), takes it only from its hub link (a command from the hub's link, not a
  window: the same gate as `FlowCheckRun`) and under its own policy (`flow = give_and_check`). An unknown or finished `run_id` is
  answered `CommandOk` too (it is a no-op; the writer needs no proof).
- The hub sends it **where it drops an answer it would have waited for**: when `pause_pinned` pauses a run with a check out, when a
  stop or a replace drops the flow with one out (today the node is told by the flow's own `FlowStop`/`FlowEnable`; this makes the
  case by run id exact), and when it gives up on a check it counted lost (the check's time plus margin passed).
- No new text for people: the window's wording of the pause does not change.

### B. Reuse `FlowStop` with `task_id` (no new message)

The hub would relay the owner's one-task `FlowStop` (ADR-0169 decision 7, t-6653) to the check's machine. Not recommended: on a node
that keeps a **shared** project's flow, `FlowStop.task_id` ends the node's own board's run of that task (`stop_flow_run`), which a
shared project's node does not keep; it would also take back the task's untyped gives, which a pause must not. It overloads a message
whose meaning is the owner's Stop, and the schema rule is "never change the meaning of a published message".

### C. Do nothing

Keep the bounded loss above and the line in follow-ups. Reasonable while pins are rarely edited with a check out; the cost of A is one
message, one capability and a hub/node pair of tests.

## Consequences

- With A, a pause (or any drop of a check's answer) ends the check within one watcher step on a machine that has the capability; an
  older machine behaves as today. No behaviour changes for a person's own board (the node's broker ends its own checks already).
- Hub-side: one send at the three places above, to the machine named in the check's request (`agent_id`'s node), gated by the
  capability. Node-side: the command arm and `FlowChecks::end_run(run_id)`. Tests: hub (the pause sends it once, to a capable node
  only; a lost check sends it), node (ends the right run, ignores a wrong flow hash and an unknown run, refuses a command not from the
  hub's link), protocol golden fixture for the message (added, never edited).
- Risk class: the hub's flow path and the node's check runner, so an independent review before the push. The schema step follows the
  maintainer's OK and lands first as its own commit (AGENTS.md; `scripts/check-schema.sh`).
- The proof of the problem is cheap: a hub test that pauses a pinned run with a check out and shows no message reaches the node is
  red-first today; the node-side half is part 1's `a_running_check_is_ended_when_its_holder_no_longer_holds_the_task`.

## Questions for the maintainer

1. A, B or C? Recommended: **A** if a flow's checks may change a checkout (they may), otherwise C is acceptable.
2. If A: the field numbers are taken when the step starts (the schema reservations the leader keeps).

Answered 2026-12-19: **A**, with the schema OK; the field numbers are taken from the leader's reservations when the schema step starts.
