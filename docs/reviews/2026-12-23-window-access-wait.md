# Window access during a slow hub store

23 December 2026 · t-13504 · Linux x86-64

A window command waited for the hub store on the runtime worker. With one worker and a two-second hold, a second window could not receive its heartbeat reply until the hold ended. The single-worker test was red on bb9f8f66d with only the test added. A revoked session was refused after the hold, with no command dispatched and no private data sent.

The candidate checks the same store connection without parking the runtime worker. If the first try finds a busy store, the window joins a fair, single-permit queue for that hub. Only the holder retries at 1 ms intervals. Other windows await their turn and keep their queue place while validity is checked. It makes no access decision until it holds the original store mutex, then uses the existing expiry, renewal, role and grant transaction. The initial check is bounded by the opening frame limit. Later checks end with a refusal at the connection's existing silence limit, 90 seconds for a browser window and 600 seconds for a terminal client. A lost lease ends it earlier. An already-read, permitted command can proceed if the peer disconnects during the wait, as it did before this change.

The single-worker test is green with the candidate. A second window receives its heartbeat before the first store hold ends. Revocation through another handle then refuses the first window without dispatch. Focused tests also cover expiry during the wait and after clock rollback, in-process sign-out, role change, renewal, cancellation with no late dispatch, lease loss, and one valid command routed exactly once. The final library suite passed 1,783 tests with zero failures and 24 ignored. Hub and CLI Clippy with all targets and warnings denied passed.

A six-round localhost benchmark sent 100 terminal inputs per path per round and measured from window send to router receipt without a store hold. The median round p95 was 654 µs through the existing access call and 661 µs through the candidate. The first isolated round was 706 and 814 µs, so this measurement cannot establish a smaller difference than run-to-run noise. It is a Linux debug build on one machine, with no remote network or OS scheduling guarantee.

An earlier draft let each waiting window retry on its own with a 2 ms cap. With 64 actual windows and a writer holding the store for 20 of every 25 ms, three isolated runs gave old-path route p95 values of 107–201 ms and independent-retry values of 241–491 ms. All windows finished before one second, yet the route regression was clear. This led to the single-permit queue above.

With the fair queue, three isolated 64-window runs under that 20/25 ms hold gave old-path route p95 values of 75.2, 97.0 and 97.4 ms, and queue values of 125.5, 149.8 and 172.2 ms. The queue adds roughly 50–75 ms at that percentile while every route remains under one second. Process CPU was 0.17–0.19 s for the old path and 0.17–0.18 s for the queue per 1.15–1.16 s run. In three paired one-window runs, the median round p95 under a 5/10 ms hold moved from 5.723 to 6.863 ms, and under a 20/25 ms hold from 20.990 to 21.737 ms. A one-time 100 ms hold produced a maximum around 100.7 ms old and 102.6 ms queued. These are localhost debug-build measurements, not a production latency guarantee.

The benefit gate measured a second window's 50 heartbeat replies while the first window sent commands and waited on the store, all on one hub runtime worker. With a steady 20/25 ms hold, the old path's heartbeat p95/max were 218 µs/121.2 ms and the queue's were 303 µs/76.9 ms. With a one-time 500 ms hold, old was 182 µs/519.0 ms and queued was 161 µs/0.233 ms. The low p95 reflects one large stall among 50 replies; the max captures the blocked window. This was one isolated run per path and scenario.

The candidate left four other waits on the window path: the reply audit, GitHub grant verification, unanswered audit completion and the takeover check. It changed only session access and the waiting behavior at the window's six entry points.

## The rows of answers (t-15856, 27 December 2026)

A routed command has a `sent` row when it goes out and its end when the machine answers. Both were written on the runtime worker. They are still written there when nothing competes: the write then uses no busy timeout, so it never waits. When the store is in use, here or by another process, the row goes to the hub's one queue of rows (`crates/agora-hub/src/ended_rows.rs`), written in order off the workers. A command goes out at once in both cases. An answer still never leaves before its row: the window that asked waits for it, with everything else that window gets, and no other window does. An answer the machine has given is not turned into a timeout by that wait. A person's approval decision always goes through the queue.

Release build, macOS arm64, one runtime worker, an in-memory store, ten alternating runs. One window has 100 commands on their way, the store is taken, and the 100 answers come; the other window sends 50 heartbeats. The numbers are medians of the ten runs, with the range of the longest wait.

| | Before p50 / p95 / longest | After p50 / p95 / longest |
|---|---|---|
| Heartbeat, store held 20 of every 25 ms | 25 / 33 µs / 30.0 ms (22.6 to 30.7 ms) | 25 / 31 µs / 0.04 ms (0.03 to 1.7 ms) |
| Heartbeat, store held once for 500 ms | 32 / 46 µs / 512 ms (502 to 512 ms) | 30 / 44 µs / 0.06 ms (0.05 to 0.32 ms) |
| Command and answer, store free, 2,000 a run | 45 / 78 µs / 0.27 ms | 45 / 77 µs / 0.25 ms |

With a free store the p50 was 45 to 46 µs before and 45 µs after in nine runs, 51 µs in one. `heartbeats_while_answers_wait_for_a_held_store` measures it. A free store on a slow disk is not mended: its rows are still written on the worker and hold up the other windows for as long as the disk takes. The one row of a command the hub answers itself (a refusal, a terminal size that does not change) goes the same way, and its answer waits for it. What such a command does in the store besides is still done on the worker, and so are GitHub grant verification and the takeover check ([follow-ups](../backlog/follow-ups.md)).
