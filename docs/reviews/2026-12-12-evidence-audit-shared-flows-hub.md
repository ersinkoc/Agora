# Evidence audit: shared-project flows, the hub's side (t-6451)

Date: 2026-12-12. Baseline: `0d04f1aea`. Machine: blackview, Linux x86_64. The auditor (agent-235) did not write the feature (t-6269,
agent-75). A fresh read-only reader made the first hunt from the contract and the code, and a candidate counts only once it was
reproduced on the baseline. agent-227 audited the node's check run (t-6181); this audit stays on the hub's path.

## Scope

ADR-0169 Amendment A as built by t-6269, from the schema step `5d28e2fd3` to `8399850d3`, and the fix for refused checks `8d6cd5339`:
the hub's runner, the give and its reference, the claim gate, the check relay and its answer, and the window commands that drive a
shared flow. It is read against ADR-0169, `docs/specs/flows.md` and the threat model.

## Method

Finding numbers start at F2670.

- **Proofs** ran on the baseline with a control and printed `PROBLEM CONFIRMED` in two runs before any change. They are cases of the
  hub's own shared-flow test (`the_hub_gives_a_shared_flows_task_and_the_machines_claim_stores_the_run`), on a real hub store with a
  machine link registered in the router; no machine runs anything.
- **Fixes:** each regression test was seen failing on the baseline, then passing three runs in a row.
- **Setup:** an export with its own target folder. No real agent or account was used.

## Findings

### F2670: a check out at the owner's Stop leaves the run waiting for good once the flow is enabled again (Medium)

- **Contract:**
  - `flows.md`: Stop, the expiry or a run paused otherwise "end the check still running, and its answer is dropped".
  - ADR-0169 decision 7: Stop ends a running check and drops its result.
  - Amendment A: the owner enabling the same flow again resumes its run.
- **Root cause:** a pause (Stop, the expiry, a spent budget, a halt) kept the run at `CheckSent` with the ended check's id. The ended
  check's answer, or its wait's end as lost, was dropped because the run was paused. `RunState::resume` cleared only the pause, so the
  resumed run waited on that id, with no timer and nothing left to answer it. Only a hub restart (which loses the check) moved it on.
  `8d6cd5339` fixed the same shape for a refused check only.
- **Reachability:** the owner presses Stop while a check runs, then enables the same flow again. No other party is needed.
- **Proof:** control (a lost check, the flow enabled again): "checks sent again 1". Case: "paused None; still at check sent: true;
  checks sent in 20 s of ticks: 0", twice.
- **Fix:** `RunState::resume` puts a run still at `CheckSent` back at the check's step, so the check is sent again with a new id. A
  late answer of the ended check no longer matches. The run code is shared, so a machine's own board is fixed too.
- **Regression tests:**
  - core: in `a_restart_repeats_no_committed_give_and_no_check_that_was_sent`, a check out at a Stop, the expiry or a spent budget is
    sent again at the resume;
  - hub: in the shared-flow test, Stop with a check out, its lost answer, the same flow enabled again. The check is sent again once,
    with a new id, and the ended check's late answer is not taken.

  Both were red on `0d04f1aea`, then green 3/3.

### F2671: automatic pickup claims the card the flow is giving (Medium)

- **Contract:** ADR-0169 Amendment A and `flows.md`: while the flow stands at a give with the card in hand, the card "is claimed only
  with the give's reference", and any other claim, an agent's own included, is refused `flow.not_enabled` `reason` `giving`.
- **Root cause:** the gate is in `Hub::board_call` on the `task_claim` path. `task_take_next` (ADR-0131) returns earlier into
  `take_next`, which claims an eligible card through the board directly and never asked whether the flow was giving it.
- **Reachability:** the owner turned on automatic pickup for the project and marked the card, with Review on. While the flow's give
  waits (in flight, plan limits spent, no reachable agent), an idle agent on a pickup machine calls `task_take_next` and gets the card.
  That agent need not be bound to the slot, and its machine need not take part in flows. The run then ends (`task_gone`), or the bound
  agent's claim is refused and the run pauses.
- **Proof:** control (the bound developer's own `task_claim` during the give): refused. Case: its `task_take_next`: "t-1 Claimed;
  outcome claimed", twice.
- **Fix:** `take_next` leaves out every card `flow_gives_next` holds, the same rule as the claim gate.
- **Regression test:** in the shared-flow test, with pickup on and the card marked, `task_take_next` during the give answers `empty`
  and the card stays open; the flow's give then claims it. Red on `0d04f1aea` with F2670's core fix only (outcome `claimed`), then green
  3/3.

## Lows, recorded

- **"Tell the leader once" is one in-memory slot per project** (`Hub::give_waits`; in `docs/backlog/follow-ups.md`). A bound agent
  that stops and starts again makes the
  reason alternate, and the leader is told again each time. A new task waiting on plan limits after the first left the run is never
  told. A failed send still uses up the "once".
- **A spent budget was relayed to the machines as an enable** (`flow_relay` sent `FlowEnable` for `BudgetSpent`), where `flows.md`,
  the runner's own comment and ADR-0169's "a stop only narrows" say the machines are told it as a stop, as the expiry is. Fixed in the
  second commit: `flow_relay` sends `FlowStop` for a spent budget. Its test, in the hub's shared-flow run test, was red, then green
  3/3. The owner's Stop of a flow whose budget is spent is still refused (`flow.not_enabled`); the machines no longer keep it, so
  nothing runs there.
- **After a hub restart** an enabled shared flow runs again only once something loads that project's board (a machine's board call).
  Not proved; in `docs/backlog/follow-ups.md`.

## Checked and sound

- **Give target:** a give goes only to a running agent, not forgotten, on its machine, in the project, with the recorded first run, on
  a link that agreed `flow.shared.v1`. The router refuses a flow give or `FlowCheckRun` to any other link.
- **Forged gives:** a window's `TaskDispatch` carrying a flow give is refused for every role.
- **The give's reference:** 24 random bytes, bound to machine, agent, project and task, with a 2-minute life checked at the peek and
  at the consume. The peek does not consume. A reused reference is refused, because the run no longer equals the one it was given
  from.
- **The claim:** the reference, the flow's sha, Enabled and the run are checked under one hub lock, and a failed store undoes the
  card and the flow together.
- **The restart edge:** a claim with a lost reference, or none, is refused `giving`, and the card is given again once.
- **Check answers:** taken on the asking link's own reply, by `run_id`, once, with the tail capped at 4 KiB on a character boundary.
- **Window rights:** enabling and stopping are the unscoped owner's only. A window's `FlowCheckRun` is refused. Other windows see flow
  changes without the statement and the actor, and the flow's history is the owner's only.
- **Persistence:** the run is stored with the card change in one board store. A check out at load is made lost.
