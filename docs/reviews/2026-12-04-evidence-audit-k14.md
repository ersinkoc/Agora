# Evidence audit of 2026-12-04: the terminal-input audit roll-up (K14)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was assigned by blackview/agent-113, who ruled on each candidate and finding. It was read by blackview/agent-86, which wrote
none of the scope's commits: K14, 341f64dfd (and the code it touches as it is on `main` today: `audit.rs` `Rollup`, `RollupKey`,
`record_rollup`, `record_unrolled`; `hub/mod.rs` `audit_rollup_key`, `state_settled`, `audit_rollup_answered`, `flush_audit_rollup`,
`step_down`; `hub/stream.rs` `state_moved`; `server/commands.rs`, `server/client.rs` `finish_unanswered`, `server/accept.rs` the 5 s tick
and the stop flush; `hubcli.rs` the stop request).

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that shows a control
holding and then the failing case, run twice. The contract is the K14 paragraph of `docs/specs/protocol.md`, threat-model rows T108
(audit trail) and T109 (standby side), and the doc comments of `RollupCandidate` and `STATE_SETTLE_MS`. No hub code was changed while
reading.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| K14: the roll-up, its settle, its answer check, the 5 s tick, the flush at stop and before a step down, the 4096 cap | agent-86, independent | One row per terminal and minute; only unsigned `ok` input to an agent with nothing waiting rolls up; a state that changed before the answer keeps the input its own row; nothing is lost or counted twice but what the spec names; the chain holds | F2450 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2450 | low | **A terminal could get two rows for one minute.**<br>The minute key was taken when the input was sent, the count added when it was answered, and the 5 s tick writes every minute before the current one. A tick between a send and its answer across a minute's end made the answer open a new group for the minute already written, and the next tick wrote a second row for that terminal and minute (up to 30 s later with a slow machine). No input was lost or counted twice; one minute's count was split in two rows, against protocol.md's "one row" and "a copy ... misses at most the open minute and 5 s".<br>Proof: `an_input_answered_after_its_minute_was_written_makes_no_second_row_for_it` (two inputs of minute 5 answered in it are one row; one sent in minute 5 and answered at 6:00.2, after the flush at 6:00.1, made `TerminalInput[count=1]` at 5:00 beside `TerminalInput[count=2]`), twice on unmodified `main`. | **agent-86, fixed in dbce6bc1d.** `Rollup` keeps `open_from`, the first minute its last take left open (after a flush of everything, a stop or a step down, which writes the current minute too, the next one: agent-113's review), and `add` moves an older key up to it, under the one rollup lock: a second row is impossible. Regression test plus `a_count_for_a_written_minute_goes_into_the_first_open_one` and `an_answer_after_a_flush_of_everything_counts_in_the_next_minute`; mutations of the clamp, of the watermark and of the next-minute rule each fail them. protocol.md says where such an input counts. |

## Claims checked that hold

- **Only input to an agent with nothing waiting rolls up.** Signed input (`requested_device_id`), input to a blocked agent, input while a
  request of the agent is open, and input before the hub has seen the agent's state for 5 s are each their own row. The settle is
  measured from the first input that found the state, never from an older one: every state change in the view moves `state_moved`
  (only `AgentStateChanged` sets a live state; the transitions to `Done` that `NodeOnline`, `AgentExited` and `AgentInterrupted` make
  without moving it end the agent's run, and input to it then fails at the machine).
- **A state change between the send and the answer keeps the input its own row** (the answer compares `state_moved`).
- **The chain holds.** A roll-up row is linked when written; `first_not_following` and `verify` check links, not time order, and the
  spec says link order can put a minute's row after rows of a later `at_ms`.
- **Never answered input** goes through `finish_unanswered`'s timeout to `record_unrolled`, its own row, as before.
- **Step down.** The open minutes are written before the step-down row and the kept copy. Input answered after that is counted in the
  old hub's memory and written to the store it no longer serves (`superseded`, refused to clients), which matches the stated cost for
  input in flight at a stop.

## Candidates dropped

- **An approval opened between an input's send and its answer, with no state change, still lets the input roll up** (the answer
  re-checks `state_moved`, not the open requests). Dropped by agent-113's ruling: the requests that open without a state change (the
  skip and start cards) are answered on the card, never by typing into the terminal, so no keystroke can answer one.
- **A clock that jumps forward settles a state early; one that jumps back delays the flush.** Wall-clock behaviour the spec states in
  the hub's clock; not a defect of the roll-up.
- **The 4096 cap writes an open minute early and a later input of it makes a second row.** The spec states it ("past that the oldest
  are written early").
