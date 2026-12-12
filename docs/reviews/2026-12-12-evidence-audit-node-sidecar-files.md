# Evidence audit: the node's new private sidecar files (t-6472)

Date: 2026-12-12. Baseline: `b33c7e34d`. Machine: blackview, Linux x86_64. A fresh read-only reader made the first hunt from the
contract and the code, and a candidate counts only once it was reproduced on the baseline.

**Own code:** the auditor (agent-235) wrote 858eb0663 (t-6413 F2650: `plan-windows` and the ledger's `mail_resumes_ms`). All three
findings fall on that commit. The lead was told before the hunt and reviewed these fixes with that in mind.

## Scope

Four files the node started keeping on 2026-12-12:
- `local-task-boards.rows-aside.json` (t-6454, `2e124f430`);
- `start-grants-starts` (t-6456, `d3bc05f0d`);
- `plan-windows` and the session ledger's `mail_resumes_ms` (t-6413, `858eb0663`).

Hunted for:
- a link or swapped file followed;
- the wrong mode;
- an unbounded size;
- a crash mid-write that under-counts;
- a crafted or damaged file that makes a bound fail open.

Read against `docs/specs/mesh-tools.md` (the resume for mail's bounds and plan gate), ADR-0167 Amendment B, ADR-0170 and the
threat model. `spawned-processes.json` (t-6465, `65a9889ce`) landed during this round and is left for a second one.

## Method

Finding numbers start at F2690.

- **Proofs:** each ran on the baseline with a control and printed `PROBLEM CONFIRMED` in two runs before any change. They are node
  unit cases.
- **Fixes:** each regression test was seen failing on the baseline, then passing three runs in a row.

## Findings

### F2690: after a restart, the first plan reading of another kind drops a kept plan limit (Medium, fail-open)

- **Contract:** `mesh-tools.md`, "a node's restart within the hour resets neither: a window counts until its reset time".
- **Root cause:**
  - The quota gate is new at each start, and its `sent()` holds only this run's readings.
  - `Notices::set_plan_windows(quota.sent())` replaced the whole list and rewrote `plan-windows`.
  - Readings come only from running agents. So with kind A's window kept as `exhausted` and a kind-B agent running, B's first
    reading after the restart dropped A's window from memory and from the file.
  - A dormant A agent was then resumed for mail against its exhausted plan. The same held for a reading of another window of A's
    own kind.
- **Proof:** A exhausted with an hour left, then a restart.
  - control (A read again): `(Some("exhausted"), Some("exhausted"))`;
  - case (B read): `(Some("exhausted"), None)`.
- **Fix:**
  - The windows read at start are kept apart, with when each was kept.
  - Each reading merges with the kept windows still in force that no reading of the same kind and reset time replaced.
  - Those are written back with their own kept time, and they drop at their reset (or after an hour when they have none).
- **Test:** `a_kept_plan_limit_holds_until_its_own_window_is_read_again_or_resets`:
  - another kind read, then another window of the same kind: the limit holds and is kept in the file;
  - the same window read again replaces it;
  - past its reset it counts no more.

### F2691: a wall clock set back reopens the resume bounds at a restart (Low-Medium, fail-open)

- **Contract:** the same sentence; ADR-0167 Amendment B point 5 (3 per agent and 10 per machine an hour).
- **Root cause:**
  - `MailResume::seed` left out a kept resume time in the future.
  - After the clock was set back (NTP, a VM resumed), the resumes of the last minutes read as future. A restart then forgot them,
    and up to 3 more per agent and 10 per machine went through.
  - `start_grants` counts such a time as now.
  - On Windows, std's `Instant` cannot go back past the machine's start, so `checked_sub` also dropped a resume older than the
    uptime. A reboot within the hour after resumes would reset the bounds. This is read from std's source, not proved: it needs a
    Windows run.
- **Proof:** three resumes in the last minutes, then the clock set back ten minutes before the restart.
  - control: `Err("resume_budget")`;
  - case: `Ok(())`.
- **Fix:** a future time, or one the clock cannot place, counts as now. It holds its place for the window at most and never opens
  the bounds.
- **Test:** `a_clock_set_back_keeps_the_resume_bounds_through_a_restart`, with the clock steady, set back 10 minutes and set back
  almost an hour. `seeded_resumes_count_against_the_bounds` now counts the future time.

### F2692: a FIFO at `plan-windows` holds the node's start for good (Low)

- **Contract:** the node's other small private files are read with the platform's no-follow, regular-file, size-capped read:
  `read_small_regular_file_no_follow` (rows-aside) and `read_private` (start-grants-starts).
- **Root cause:** `set_plan_file` read `plan-windows` with `std::fs::read_to_string`. That follows a link, waits on a FIFO and reads
  any size, in `Node::new`.
- **Reach:** only the owner's own user can write the data folder (threat model), so this is Low.
- **Proof:**
  - control (a regular file): returned within 3 s;
  - case (a FIFO): did not return.
- **Fix:** `read_small_regular_file_no_follow(path, 64 KiB)`. A link, FIFO, device or larger file is refused with a log line and
  counts as none kept, as a missing file does. This was the lead's choice: only the owner can plant one.
- **Test:** `the_plan_file_is_never_read_through_a_fifo_or_a_link`.

## Lows

- **Fixed (the lead asked for both), not provable red:**
  - **A resume for mail was written to the ledger after it started, and a failed write was ignored.** A crash in between, or a
    write that failed until a crash, let one resume go uncounted. Now the time is written before the resume starts, as a start
    grant's start is. A write that fails stops the resume (`skipped reason=failed`, its senders told `gone`, the agent stays
    dormant). `Ledger::note_mail_resume` returns the write's result. Test: `a_mail_resume_that_cannot_be_written_says_so`.
  - **`start-grants-starts` was written with `write_private`, which syncs the folder best-effort only,** before the start it counts.
    Now it uses `write_private_durable`, as the platform asks for a record taken before an external effect.
- **Recorded in `docs/backlog/follow-ups.md`:** a transient error writing the rows-aside sidecar (disk full, EIO) is taken as a
  store that cannot be read. The whole board is set aside for the run, and comes back at the next start. A sidecar near its 16 MiB
  cap would repeat this at every start.

## Found sound

- **start-grants-starts:** read no-follow with a 4 MiB cap and owner checks. Future, huge or duplicate times are clamped to now and
  capped. A malformed or foreign file fills each grant's hour (fails closed).
- **rows-aside:** owner-only and durable, read no-follow with a 16 MiB cap. It is written before the store, so a crash in between sets
  the same rows aside again, once. Card text never reaches a log line or doctor.
- **mail_resumes_ms:** at most 3 per agent on read and write. A running entry is never pruned by age.

## Round 2: `spawned-processes.json` (t-6465, 65a9889ce)

A fresh read-only reviewer hunted first. Each proof ran twice on 33099dcf6 with real `sleep` children (Linux), a control first.
The file is agent-225's; they agreed to the fixes.

### F2693 (Medium): a process renamed after its spawn was left running, unrecorded and unlogged

- **Contract:** protocol.md (`agent.stop`, t-6465): a node killed before its next tick leaves the process "found at the next start".
- **Root cause:** the hook reads the identity microseconds after the spawn, and `same_process` also asked for the same name (save the
  Linux scope helper's). A launcher that hands over to the agent's program in place (an npm `#!/usr/bin/env node` script, a shell's
  `exec`) is recorded under the launcher's name. At the next start the name differs, and `reconcile` let the row go silently.
- **Reach:** macOS, and Linux without the scope helper; every agent started through a launcher.
- **Proof:**
  - control (`sleep` spawned as itself): `EndedForgotten`, the process ended;
  - case (`sh -c 'sleep 0.3; exec sleep 30'`, recorded as `sh`): nothing done, the process still running.
- **Fix:** the record matches on pid, start time and boot only; the start time already tells a reused pid apart. The kill and the
  ledger use the identity read now (the program's own name), and the kill checks it again. The ledger's own take-up rule (ADR-0060)
  is unchanged.
- **Test:** `a_process_that_renamed_itself_after_the_spawn_is_still_found` (red on 33099dcf6).

### F2694 (Low-Medium): a row whose handling failed was lost for good

- **Root cause:** `take_all` empties the file before `reconcile`; a refused end, or a ledger that could not be written, dropped the row
  with no log line. The process kept running with nothing left for the next start.
- **Proof:**
  - control (the end works): handled 1, rows left 0;
  - case (the end refused): handled 0, rows left 0 (expected 1).
- **Fix:** `reconcile` also returns the rows whose process still runs but could not be handled, as they run now; the node logs each and
  keeps them (`SpawnRecord::keep`, at most 256, beside the rows noted since). A row whose process is gone is let go.
- **Test:** `a_row_that_could_not_be_handled_is_kept_for_the_next_start` (red on 33099dcf6).

### Lows

- **Fixed:** the doc sentence for the holder (below) and the log words for a process whose agent the ledger does not hold (a sign-in's
  terminal is one too, not only a forgotten agent).
- **Recorded in `docs/backlog/follow-ups.md`:**
  - with the holder, an agent started just before its node was killed is ended at the take-up (the ledger names its holder only from
    the next tick), not found as still running;
  - the hook writes its file under the supervisor's lock for a folder start and a sign-in's terminal;
  - the tick's look matches the ledger on pid only.

### Found sound

- Nothing in the file can make the node signal a process it did not start: a row must match pid, start time and boot, the kill reads
  the process again (one handle on Windows), the pid is a `u32` over 1, and the node's own group is never signalled.
- The read is no-follow, regular files only, 256 KiB. At most 256 rows, written whole under one mutex, one writer per data folder.
- A process cannot be both adopted and ended: agents taken up from the holder are skipped, and a pid the ledger already holds is let
  go.
