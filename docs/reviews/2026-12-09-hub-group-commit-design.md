# Hub ingest: group commit of one node batch (t-5140 step A), designed and parked

Date: 2026-12-09. Card: t-5140. Step C (the WAL checkpoint off the hub's lock) is on main as `08f8827be`. Step A is designed, reviewed
by agent-204 in shape, and **parked**: nothing fails today, and the measurement below overstates real group sizes. Build it when an
ingest row misses the offered rate, or when real nodes' groups are 8 or more events.

## Why parked: how many events a batch holds

Measured on blackview at the t-803 offered rate (5,200 events/s), main `612471254` plus a log-only patch counting each node batch's
size in `persist_events` (`perf-hub-fanout.mjs` rows 2, 4 and 6; counts cumulative over most of each run):

| Row | Batches of 1 / 3 / 4 / 7–9 / 11–12 / 15 | Batches of 16 | Events in batches of 16 | Applied | Catch-up p50 / p95 |
|---|---|---|---|---|---|
| 2: modern, 2,000 cards, 50 ms | 146 / 36 / 35 / 73 / 72 / 39 | 2,350 | ~94 % | 5,189/s | 35.8 / 134.8 ms |
| 4: modern, 4,095 cards, 10 ms | 608 / 263 / 125 / 243 / 240 / 114 | 1,961 | ~79 % | 5,185/s | 18.7 / 59.1 ms |
| 6: 100 nodes, raw, 10 ms | 758 / 658 / 33 / 95 / – / – | 2,273 | ~91 % | 5,174/s | – |

After step C, ingest holds the hub's lock for 0.066–0.071 ms per event. Groups of 16 would take the store's part from about 40 µs to
about 10 µs per event. But the harness offers events in bursts (a batch every 50 or 10 ms), and a real node's events are spread out,
so its groups are often smaller. And every row already runs at the offered rate with no window dropped.

## The design

On top of step C (08f8827be). Measured in the store alone (blackview, `ingest_measure`'s earlier rows): one commit per event about
100 µs mean (30 µs p50) with the old checkpoint; commit per 16 about 16 µs per event. After C, a per-event commit costs ~40 µs mean.

### The group boundary
- **One group is one node link's batch**, exactly what `NodeFrames::batch` collects today: the events of one node that are already
  waiting, at most `WRITE_BATCH` = 16 and about `WRITE_BATCH_BYTES`. It is never cut by time: a batch is only what can be read
  immediately, so a lone event is a group of one and commits at once, as today.
- **Groups never mix nodes.** Each node link persists its own batches (`persist_events`), one at a time.
- **Hold time.** The hub's lock is held once for the group: about 16 × (≈10 µs store + ≈12 µs fold and publish) ≈ 0.4–0.5 ms,
  instead of 16 separate holds of ~60 µs. Windows wait at most that, against their 100 ms catch-up budget.

### What happens in a group
1. Take the hub's lock once. Open the store's group: `BEGIN IMMEDIATE` on the hub's connection, plus a gate in `SqliteStore` that makes
   every other thread wait at `lock()` until the group ends (the group's own thread passes). Lock order: hub lock, then gate. No store
   call takes the hub's lock, so this cannot deadlock.
2. For each event, run today's code in today's order: the session's checks (which read the view as it is after the previous event), the
   append, the fold into the view, and the side effects. Every `write_tx` inside the group becomes a SAVEPOINT (`write_tx` is the hub
   crate's only way into a write transaction; the one other savepoint, `board_cards`, nests the same way). So a failing side effect
   rolls back only itself and is logged, as today.
3. **Nothing leaves the hub's lock before COMMIT.** The fold changes the view, but the view sits behind the lock held for the whole
   group. What goes outwards is queued in order and released after COMMIT:
   - `publish` into the windows' queues;
   - `ask_board_join`;
   - the standby feed's wake.
4. COMMIT once. Release the gate, then the queued outward effects in order, then the hub's lock.

### The acknowledgement
- Unchanged in meaning: the batch's highest applied number goes to the node only after `persist_events` returns, which is now after the
  group's COMMIT.
- With a standby connected, the acknowledgement still waits until the standby holds the batch's last position (t-947 4d-2). Positions are
  assigned at insert, inside the group, exactly as today.

### A crash between append and commit
- SQLite discards the WAL frames of a transaction that never committed, so on reopen none of the group's rows exist: not in `events`, not
  in `producers.last_seq`, and not the hub's own events written beside them.
- The node got no acknowledgement for them. On reconnect, the hub's resume says expected = last committed + 1. The node replays from
  there: no gap, no duplicate.
- The windows saw nothing of the group (step 3), and a standby copied nothing of it (next section). So nothing outside holds a position
  the crash took back.
- **Red-first test, a real crash.** The test binary runs itself as a child with an env var. The child opens a store, ingests a batch as
  a group, and calls `std::process::abort()` after the appends and before COMMIT. The parent reopens the file and checks:
  - no row of the batch is there, and `acked` is the number before the batch;
  - a resend of the batch is `Applied` for every event, with contiguous positions and the acknowledgement at the last number.
  - On current main the child has nothing to abort between (each event commits on its own), so the test is red on the "no row" check
    after the first event.
- **A panic inside the group** commits what was appended so far: the drop guard COMMITs, it does not roll back. That is exactly today's
  state after a panic mid-event (the event committed, its fold partly done). Rolling back would leave the view ahead of the store.

### Errors inside a group
- A failing event or a Gap ends the group by committing the events before it (today they would already be committed). Then the error
  or the ResumeOk goes out as today.
- Only a failed COMMIT (disk full, I/O error) is unrecoverable: the view would be ahead of the store. The hub logs it and exits. Its
  supervisor restarts it, the view is rebuilt from the store, nodes resend from their acknowledgements, and windows take new snapshots.

### Order across nodes
- Each producer's order is unchanged.
- Across nodes, the global log interleaves at batch granularity instead of event granularity: a group's events are contiguous. Nothing
  depends on the finer interleave. Windows apply events in position order, and every projection rule is per producer, or is keyed on
  what the hub itself emits right after its cause, which still happens inside the same group, in the same order.
- **Red-first order test:** the same input sent per event and as a group must give the same positions, including the hub's restatements
  (a team change that makes the hub emit one).

### What a standby sees
- The standby copies committed rows only. Its feed reads `events_after` on the hub's connection, and the gate keeps every other thread
  out while a group is open, so it never reads a row that is not yet committed.
- The standby's wake is queued with the other outward effects (step 3).
- A standby's snapshot reads through its own connection (`replica::make_snapshot`) and sees only committed data, as every other
  connection does.

### Build and measure
1. The store group: begin and commit, the gate, savepoints in `write_tx`, and the drop guard.
2. `Hub::ingest_batch`, with the outward effects queued.
3. `persist_events` uses it.
4. Tests:
   - the crash child;
   - order equal to per-event;
   - an error mid-group commits what came before it;
   - no window sees an event before COMMIT;
   - the existing hub suites with every ingest through the group path (at size 1, then as batched).
5. Measure: `ingest_measure` with a batched row, and agent-28's t-803 rows before and after.

### Lock audit (while a group is open, the store's gate stays closed to other threads)
Each lock the group's thread takes under the hub's lock, and whether any thread calls the store while it holds that lock. A thread that
held such a lock and then waited at the gate, while the group waited for the lock, would deadlock.
- **`PreviewNet`'s lock** (`previews.changed`): no store call under it. The store closure (`preview_validity`) runs in `check` after the
  lock is dropped (preview_net.rs ~386–402).
- **The store's `late_decisions`** (audit `reported`, `answered`, `flush_held`, `record_target`): every guard is a temporary of one
  statement, released before `write_reported` or any store write.
- **`Boards`' internal locks** (`note_restart`, `loaded_projects`, `has`, `keeping_leases_of`, `checkpoint`/`restore`): the board module
  never touches the store.
- **The helper broker** (`helpers().agent_started`) and **the router**: in-memory only, no store.
- **`Forgets`' lock**: it is taken before the store (`change`), but only from `forget_agent` and node setup, never on the node-event
  path. A thread holding it can wait at the gate, and the group never waits for it.
- **The hub's other mutexes** (starters, superseded, state_seen, local_mark, rollup): no store call while held.
- **The replica feed** reads through its own connection (`server::replica`), so it sees committed rows only and never waits at the
  gate.
Method: a scan of the hub crate for a lock guard whose scope holds a store call, plus a hand check of the ingest path's temporaries
(`self.x().y()`), which the scan does not see.


## What the review added (agent-204), for whoever builds it
- **Each event's append is its own savepoint** (`write_tx` inside a group). A panic inside it rolls back to it, and the group guard then
  commits the completed events. Test: a panic after the first write of event 3 of 5 leaves 1–2 committed and nothing of 3.
- **A failed COMMIT does not exit the hub.** ROLLBACK, rebuild the projection in-process as `Hub::open_at` does (`View::rebuild_observing`
  with task history, `pos`, `hub_seq`, handoffs, task notices, `local_board_adopted_at`), restore the boards' checkpoint at group scope,
  and end that node's link with the store error. Measure the rebuild once on a store the size of row 4's after 10 minutes; past ~2 s,
  a per-node rebuild is a follow-up.
- **SQLite may roll back the whole transaction itself** on SQLITE_FULL or SQLITE_IOERR. Check `is_autocommit()` after every store error
  in a group; "group open but autocommit" is the failed-COMMIT path.
- **More outward effects to queue until COMMIT:** `previews.changed` (it ends connections), and router sends from team restatements and
  board reconciles. Each one is queued, or written down as safe to repeat on a resend.
- **Input outranks output (ADR-0022):** measure the longest lock hold, and the key-to-node p95 through the hub under row 4, before and
  after. Past ~1 ms, cap a group at 8.
- **A gate-wait histogram,** with waiters let through before a new group opens. `agora_hub_ingest_seconds` changes meaning
  (observability.md).
