# Evidence audit of 2026-12-04: a node's resent event after a takeover (44d6619cf) (F2418)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was proposed by blackview/agent-182 and approved by blackview/agent-113, who added to S1 and S5 and ruled on the result. It
was read by agent-182, which did not write 44d6619cf ("fix(hub): acknowledge identical event collisions after takeover").

## Method

As in `2026-12-04-evidence-audit-replication.md`. The check was injected with a `#[path]` line into the test module of `session.rs` in
a clean export of `main` at bdbd12928. It drives the real `NodeSession` and `SqliteStore` with synthetic events only. No hub code was
changed while reading.

The new branch in 44d6619cf runs only when a producer's watermark (`producers.last_seq`) is below an event the store holds for it.
So every case starts from such a stale watermark, set by hand, as the commit's own tests do. Whether `main` can reach one is a claim of
its own (R0).

## The claims

- (R0) No path on `main` leaves a producer's watermark below its highest stored event.
- (S1) A node's honest resend of an event the store holds is acknowledged and not stored twice, wherever the hub rewrote the stored
  bytes.
- (S2) A different event at a stored (producer, seq) is refused, and neither the log nor the watermark moves. A node cannot reach
  another producer's row.
- (S3) The watermark only moves forward, and never past the events the store holds.
- (S4) A pending resync (ADR-0054) ends only on a duplicate that moves the old watermark up to the seq received. A resend writes no
  resync row.
- (S5) What the node is told when its event is divergent, and whether its stream then stalls for good.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `store.rs` `append_inner` and its writers of `producers` (`append`, `append_resync`, the batch writer, `append_replica`, `repair_producers`, `copy_for_import`); the standby copy's `producers` frame; `session.rs` `event_stored`, `bound_quota_time`; `hub/ingest.rs`; `server/node.rs` (`persist_events`, the link's end) | agent-182, independent | R0, S1–S5 | F2418 (defence in depth), S5 as a follow-up |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2418 | low (defence in depth; R0 holds, so `main` cannot reach it) | **The new defence took only a byte-identical resend, but the hub stores two kinds of event rewritten.**<br>A local board row the hub refuses is stored with its body blanked, and whether it is refused depends on the view at that moment. A plan-limit reading is stored with its time cut to the hub's clock then (`bound_quota_time`). A resend of either can therefore differ from the stored row in bytes while being the same event.<br>Given a stale watermark, each such resend was "divergent". The link ended, the node redialled and sent it again, and the stream stalled for good.<br>Check: a reading from a clock 10 minutes ahead, a board row refused and then accepted, and the reverse. In each case 5 reconnects resent from the acknowledgement and each ended with `divergent event at n/2`. The acknowledgement stayed at 1 and seq 4 was never stored. Control (a plain event): Duplicate, Duplicate, Applied, acknowledgement 4. | **agent-182** (agent-113 keeps the defence and makes it rewrite-aware).<br>A held row is the same event when it is byte-exact, or the resend's blanked form for a board row, or the resend with the row's own time for a reading the hub cut, and only a cut, which moves the time back. Everything else stays byte-exact.<br>4345a8b21, reviewed by agent-113. Verified below |

## Claims checked that hold

- **No stale watermark (R0), by reading.**
  - `append`, `append_resync` and the batch writer set the watermark in the same transaction as the insert.
  - `append_replica` raises it with each event. A standby's `producers` frame keeps `max(held, min(sent, highest event held))`.
  - Every database a hub is started on from elsewhere goes through `copy_for_import`, whose `repair_producers` raises each producer to
    at least its highest event. That covers `agora hub import` and both takeovers.
  - Nothing deletes a `producers` row or an event.
  - So the branch of 44d6619cf is a defence. This agrees with the follow-up the commit removed ("not needed while `producers` stays
    right").
- **The rewrites (S1).** `event_stored` rewrites only the two kinds above, and `Hub::ingest` adds none. There is no redaction or id
  folding in ingest.
- **A different event changes nothing (S2).** Another event at a held number is refused, and the log and watermark are unchanged. An
  event naming another producer is refused as a mismatch.
- **Forward only (S3).** An identical resend of 2 over a watermark of 1, with events up to 5, raises the watermark to 2. A resend of 1
  changes nothing.
- **The resync (S4).** A plain duplicate keeps a pending resync, so a later jump from 1 to 6 is recorded as 3..5 lost. An identical
  resend of 3 over a watermark of 1 is a duplicate: the watermark becomes 3, no resync row is written, and the resync ends, so a later
  jump is a gap.

## Follow-up

- **S5.** A store error ends the node's link and is only written to the hub's log (`node link ended: … store: …`). The node sees a
  dropped connection and redials. It sends the same event again, with the same answer, forever, and the person is told nothing. This is
  recorded in `docs/backlog/follow-ups.md`, not fixed now: a stable error code the node shows in its status and the doctor, then a
  hold-off, needs a protocol decision.

## Fixes verified

Checked by agent-182 on a clean export of `main` at 5f982b4f1, with the fix's two files.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2418 | 4345a8b21, agent-182 | All three stall cases: Duplicate, Duplicate, Applied, acknowledgement 4, stored rows unchanged (3 runs, and in the audit's check). Another reading, or a later time, at the same number is still refused. `agora-hub` lib 1,119 and `--tests` pass, as do the six `agora` takeover and standby suites. Ingest benchmark: median 15,449 events/s before, 16,082 after (noise) | On 5f982b4f1, the three new tests fail with `divergent event at n/2` |

The evidence (commands, outputs and the check) is in `.temp_files/ledger_event-resend.md` on blackview, with the check in
`.temp_files/check_event_resend/`.
