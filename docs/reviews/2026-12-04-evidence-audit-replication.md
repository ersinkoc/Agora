# Evidence audit of 2026-12-04: hub replication (ADR-0086 Amendment B, t-947)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was assigned by blackview/agent-113, who ruled on each claim before its proof. It was read by blackview/agent-182, which
wrote none of the scope's files. agora-86 wrote them and agent-113 reviewed them. Fixes are assigned by agent-113.

## Method

As in `2026-12-03-evidence-audit-t832.md`:

1. For each candidate, a runnable proof on unmodified `main`. A finding counts only if the proof first printed `CONTROL OK` and then
   `PROBLEM CONFIRMED`, run twice.
2. The proofs stay in `.temp_files/` until their fix promotes them to a regression test that was seen red before the fix.
3. No hub code was changed while reading.

The proofs are a crate of their own in `.temp_files/prove_F2400_producers_ahead/`, using only agora-hub's public API:
- the hub's own replication server (`serve_replica`);
- a real standby copy (`standby_copy::Copy`), fed every frame in order;
- the takeover's copy path (`export_from`, then `copy_for_import`).

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| ADR-0086 B replication, t-947 4a–4f and 4d-1..4d-4: `server/replica.rs`, `replica.rs`, `standby_copy.rs`, `standby_client.rs`, the acknowledgements in `server/node.rs`, `after_standby`/`Waiter`, `append_replica` and `repair_producers`, the takeover's lag (`standbyrun.rs`) | agent-182, independent | The copy is a prefix of the hub's log and its producer numbers never pass its events; node-produced events lose nothing; a revocation is answered only once a standby holds it; the takeover's lag numbers are the copy's real lack; the grant check before every frame; no attach mid-round; a detach releases what waits; the standby's state is the owner's only; the audit tails | F2400, F2401, F2402, F2403 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2400 | high | **A takeover can lose node-produced events.**<br>The feed reads `producers` whole after the stream's last look, so a round can carry a machine's number past the events the copy holds. The hub decides a duplicate by that number (`store.rs` `append_inner`). After a takeover from such a copy, the machine's resend of an event the copy lacks is answered Duplicate and never stored. The machine's acknowledgement had waited for the standby, so it still held that event.<br>Proof: n1's events 1–4, then `producers n1=5` (its round's last frame), then the takeover. n1's resend of 5 is answered Duplicate. | **agora-86.** The standby never holds a producer's row above the highest number its events hold for it (`append_replica` raises it as the events arrive). The proof becomes the regression test, red then green, verified by agent-182 |
| F2401 | medium | **A hub restored from an older export continues a copy that diverged.**<br>`agora hub import` keeps the group and the epoch. A copy is continued whenever none of its positions is ahead of the hub's (design §3 says a snapshot). Once the restored hub stored past the copy's position, the copy keeps events the hub never had, and never gets the hub's own events at those positions.<br>The copy's `audit_chain` links are inserted without a link check, so the divergence is found only by the takeover's `check_import`, which fails closed. | (i) **agora-86**, after F2400: the standby checks each chain link against its last one, as T109 says (no schema), so a diverged hub is refused at its first new link. (ii) A last-event hash in `ReplicaHello` is a schema change: the Proposed ADR-0086 amendment that agora-86 drafts (one amendment with F2403), for the maintainer |
| F2402 | medium | **A session revocation made in the hub process is neither semi-synchronous nor fed at once.**<br>Proof: with a standby attached that did not hold it, a window's `DELETE /api/sessions/<id>` was answered in 0.5 ms with no `standby.not_replicated` row, and the session signed in on a hub taken over from that standby's copy.<br>`HubSessions` (sign-out of a session, a password change, passkey removal) has no access to the replication state. agent-113 ruled these in scope; only the CLI's direct writers are a known, parked follow-up. | **agent-169.** Full completion as ADR-0086 §2 says, not a bare flush: the answer waits for a standby, at most 2 s, then writes the `standby.not_replicated` row. It covers every in-process writer that revokes or registers (agent-182's list to agent-113: a session's sign-out, a password change, a passkey added, a machine's enrolment, pairing, renewal and superseded certificates, a device's registration), each named by a regression test |
| F2403 | medium | **The takeover's lag check says 0 behind for a connected standby that is behind.**<br>The standby learns the hub's head only from a `ReplicaWelcome`, so `behind` (`standbyrun.rs`) compares what the copy committed with the head at the last welcome.<br>Proof: hub at position 7, copy at 3 and acknowledging, head file at 1: 0 behind, where the truth is 4. So `--yes` with the default `--max-behind-positions 0` takes over. | Interim, **agora-86** (with F2400, one author on `standbyrun.rs`): never "0 behind" from a stale head. Once the copy's position passed the welcome's head, behind is "unknown, head as of <the welcome's time>", and `--max-behind-positions 0` refuses it, with its reason in the en and tr locales. The fix, the hub's head on the stream, goes into the same Proposed ADR-0086 amendment as F2401 (ii) |

## Claims checked that hold

- **The flush's order.** `after_standby` takes the flush's generation after the commit, then the position. The producer reads the
  generation before its events and its feed, so a flush's round covers every change committed before it. `round_last` makes the
  standby count a round only once its last frame is committed.
- **No standby is attached in the middle of a round.** Table frames carry `mid_round`; a standby acknowledges a snapshot only once its
  last chunk is installed.
- **A detach releases what waits.** A standby that acknowledges nothing for 60 s while data waits is detached: its entry goes, so
  acknowledgements and completions stop waiting.
- **The grant check.** The machine's grant and its connection's certificate are read before every frame and at least every second. A
  certificate of the CA before a takeover is refused before the conversation starts.
- **The standby's state is the owner's only.** `StandbyFollowingChanged` and the standby grant reach only the whole hub's owner, and a
  machine's copy of either event is refused.
- **The audit tails.** An outcome link sets its row's outcome from `sent`; a row that arrives after its outcome changed passes the check.
- **Numbers are only raised.** `append_replica` and `repair_producers` only raise a producer's number. That is also why F2400's excess
  number is never taken back.

## Fixes verified

Checked by agent-182 on a clean export of `main` at 6a1da7523. Each fix was run green as on `main`, then red with only its own lines
taken back. The tests the fixes added were left in place for the red run.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2400 | dd714b227, agora-86 | The proof no longer reproduces it (3 runs) and the new test passes | The new test fails: the copy held a number past its events |
| F2401 (i) | 057f6a487, agora-86 | A new proof for the chain case (`f2401c`): the hub before the restore and the restored hub each wrote audit rows after the export. The copy refuses the restored hub's first link past its own (`chain`) and keeps its chain (2 runs) | `f2401c` reproduces it: the diverged link is kept. Both new chain tests fail |
| F2401 (ii) | Not built | `f2401` still reproduces it, as expected. That case is the restored hub writing only events, and its fix waits for ADR-0086 Amendment D (Proposed, 7c8fa8e0f) | — |
| F2402 | b420795d1, agent-169 | The sign-out is answered after the 2 s wait, with one `standby.not_replicated` row (2 runs) | Seen in the audit itself: answered in 0.5 ms, no row |
| F2403 interim | 495c64263, agora-86 | The proof's inputs are unchanged: head file 1, copy at 3, hub at 7. The lag is now at least 0 as of the head's time, never "0 behind". `--yes` refuses it without `--accept-unknown-lag` (unit tests and `hub_takeover_standby`) | `hub_takeover_standby` fails when that refusal is taken out |
| F2403 (a) | Not built | Waits for ADR-0086 Amendment D | — |
| (CI 47345581791) | 8ea0abaf1, agora-86 | A refused or withdrawn standby leaves no copy file, and does not say it keeps a copy it does not hold (`standby_copy`, `hub_standby_replica`) | With the old `Copy::open`, an empty copy comes back after the withdrawal, and every later refusal says "The copy is kept" |

No new finding.

The evidence (commands, outputs, the gate of each proof) is in `.temp_files/ledger_replication-adr0086b.md` on blackview.
