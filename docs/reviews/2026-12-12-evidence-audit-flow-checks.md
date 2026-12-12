# Evidence audit: a flow's check run on the node (t-6181)

Date: 2026-12-12. Baseline: `be85fbe88` (main). Machine: blackview, Linux x86_64. The auditor (agent-227) wrote none of the audited
code (t-6004 by agent-226, S3b-1 and t-6269 S3d by agent-42 and agent-75).

## Scope

ADR-0169 decision 4 and Amendment A decision 4, as built by t-6004 (`c1ef6f643`, `100e54e03`, `0d06353a1`) and t-6269 S3d-4a/4b
(`46a785e7e`, `804782e66`), read against threat-model rows T136 and T143:

- `crates/agora-node/src/flow_checks.rs`: `run`, `FlowChecks::start`, `end`, `end_all`, and the output, metric and tail;
- the daemon's sources (`daemon/node.rs`: policy, flow in force, vouching, the holder, the run-id store `Grants::spend_flow_run`,
  redaction) and `Supervisor::flow_check_confinement`;
- the stoppers that end checks (`control/flow.rs` `take_back_flow_work`, `mesh_server/hub_team.rs` `take_shared_flow`,
  `mesh_server/flow_driver.rs` `end_left_check`, `MeshServer` drop);
- the uplink arm (`uplink_client.rs` `shared_flow_check`, `MeshServer::take_shared_flow_check`) and the hub's send and single answer
  (`agora-hub` `hub/flows.rs` `flow_check`, `send_check`, `checked_of`, `flow_check_answered`; `server/accept.rs`).

## Method

Finding numbers are F2640 and F2641 (F2633 and F2634 are another round's, t-6413). A finding counts only with a proof that fails on
the baseline after a control that passes, run twice. Its regression test was seen failing before the fix. After the fix the unchanged
proof prints `PROBLEM NOT REPRODUCED`, and a verifier with edge cases passes three runs in a row. Every ordering is gated (channels
and a file the test writes), never a sleep. The work was done in an export of the baseline with its own target folder; no real agent
or account was used.

The focus, from the lead: argv only from the signed statement; the `flow` policy key; confinement as the narrower of launch and now;
the output cap and redaction; one result per sent check, matched by `run_id`; a Stop ending the checks; and on the hub-sent path a
forged aim, a replayed `run_id`, and a check for a holder the node did not record.

## Findings

### F2640: a Stop that lands while a check is being taken does not end it (Medium, race)

- **Where:** `crates/agora-node/src/flow_checks.rs`, `FlowChecks::start` and `end`. `start` reads the flow in force, then looks up
  the holder (the supervisor's list and the confinement profile), and only then takes the check as running under `running`'s lock.
  `end` marks the checks running at that moment.
- **Contract:** T136 ("a Stop, replacement or expiry ends running checks with no answer"); `FlowChecks::end` ("Ends the running
  checks of a flow ... They answer nothing"); ADR-0169 decision 7.
- **Reachability:** the stoppers drop the flow, then call `end`:
  - `take_back_flow_work` for the owner's Stop or another flow in its place on this node's board;
  - `take_shared_flow` for the hub's FlowStop of a shared project.

  The hub's `FlowCheckRun` and `FlowStop` each run on their own blocking task (`uplink_client.rs`), so a Stop can come between
  `start`'s read and its insert. The check of the stopped flow then ran, with the agent's rights in its checkout, and its answer
  went out.
- **Proof:** `crates/agora-node/tests/evidence_f2640_stop_during_start.rs` while it ran (kept as
  `.temp_files/prove_F2640_stop_during_start.rs` in the audit's export), run as `cargo test -p agora-node --test
  evidence_f2640_stop_during_start -- --nocapture`.
  - Control: a Stop after the check started ends it, with no answer.
  - Case: the holder lookup is held on a channel, the flow is dropped and ended, then the lookup is let go. On the baseline:
    `start -> taken, answer -> ran (outcome true, exit 0)`, twice.
- **Fix:** `end` and `end_all` count what they ended (all, per flow, per flow and task), under `running`'s lock. `start` notes the
  count before it reads the flow in force. When it takes the check, it refuses it (`flow.not_enabled`, as for a flow not in force)
  if an end of that flow or task, or of all checks, came since.
  - The flow in force is not read again under `running`'s lock: the node's runner calls `end` while it holds the board that the read
    takes (`flow_driver.rs` `end_left_check`), so that order could deadlock.
  - Another flow's or another project's end leaves the check alone.
- **Regression test:** `flow_checks::tests::a_stop_while_a_check_is_being_taken_ends_it`. It was red on the baseline
  (`unwrap_err()` on `Ok`) and is green after the fix. It also covers another flow's end leaving a later check alone.
- **After:** the proof prints `start -> refused flow.not_enabled, answer -> none` and `PROBLEM NOT REPRODUCED`. The verifier
  (`.temp_files/verify_F2640_stop_during_start.rs`) checked:
  1. the race;
  2. another flow's end, another project's, and another task's;
  3. `end_all`;
  4. the task's own end;
  5. an end before the read, then the flow enabled again;
  6. the race repeated.

  It printed `FIX VERIFIED` three runs in a row.

## Not reproduced or not reachable (dropped)

- **A running check outlives its statement's expiry.** `FlowChecks` itself has no clock, but both runners expire the flow:
  - the node's driver ends a check left waiting (`end_left_check`);
  - the hub's runner records the expiry and relays a FlowStop to the machines (`hub/flows.rs`, `carry_team_statement` when the
    state moved).
- **A shared FlowStop misses a check of a project id in the older, unfolded form** (`github.com/Owner/Repo#root`, ADR-0115).
  - `take_shared_flow` ends with the folded id, and `end` compares exactly. A unit-level proof
    (`.temp_files/prove_F2641_folded_project_stop.rs`) shows such a check is not ended.
  - No caller can deliver it: the hub sends a check with its folded board key (`flow_drive`), and `start` refuses a request whose
    project id is not the statement's own spelling (`flow.stale_version`) before anything runs.
  - Recorded instead, unproven: such a flow's checks would always be refused there. See `docs/backlog/follow-ups.md`.
- **Read and found to hold, with no proof needed:**
  - the argv and folder are only the signed TOML's (`start` parses the kept statement's bytes, which must equal the request's and
    hash to its version);
  - the policy word is read from the file at each request;
  - confinement must be the same level at launch and now, otherwise `confinement`;
  - output: the last 64 KiB is kept, redacted as a whole before the 4 KiB tail is cut;
  - the run id is spent last and kept until the statement's end;
  - the hub takes an answer only on the reply bound to the routed request, with the sent `run_id`, and only while the run waits on
    that check;
  - the holder must be the agent this node recorded (`flow_task_holder`) and running in the project.

## Validation

See the commit message of the fix for the gate on the exact tree pushed.

## Working tree

The temporary proofs ran as `crates/agora-node/tests/evidence_f2640_*.rs` and `evidence_f2641_*.rs`; they stayed in the audit's export
(`.temp_files/prove_F2640_*`, `verify_F2640_*`, `prove_F2641_*`) and are not part of the commit. The ledger is
`.temp_files/ledger_agora-node-flow-checks.md` there.
