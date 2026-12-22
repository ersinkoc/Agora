# Evidence audit of the macOS platform code: processes and descriptors

Date: 2026-12-22. By mac/agent-36, asked for by agent-305. Baseline: `00c3bb071`. Machine: the Mac, macOS 27.2.1, arm64. A finding
counts only when it is shown twice on the unchanged code beside a control that passes.

## What was read

| File | Read |
|---|---|
| `crates/agora-platform/src/macos.rs` | Process reading, identity, start times, watcher, descriptors, machine figures, disks, signalling, listeners, priority: whole. The Seatbelt profile (`build_profile`, `walk` and what they use) and most tests: not read again, see the [confinement audit](2026-12-09-evidence-audit-macos-confinement.md) |
| `crates/agora-platform/src/unix.rs` | In part: file systems, terminals' kill, wait and drop, descriptors and spawn lock, the terminal start up to the child's environment, stop signals |
| `crates/agora-platform/src/unixhold.rs` | In part: the end of a session |
| `crates/agora-platform/src/lib.rs` | In part: process identity, tree, session and group functions |

The [round earlier the same day](2026-12-22-evidence-audit-desktop-rust-macos.md) read `macos.rs` and found nothing new. It missed both findings below:
it read the code, and neither shows without asking the system.

## Findings

- **F517800 (Medium, resource leak): a setuid program the person started was taken for gone.** macOS refuses `proc_pidinfo(PROC_PIDTBSDINFO)`
  and `proc_name` for one (`EPERM`; measured with `/usr/bin/top`), and every reader turned that into "no such process". It was in no agent's
  tree, had no name, parent or start time, and an end by identity and a session's cleanup passed it over, though the person may end it
  (`SIGKILL` is allowed: the real user is theirs). Fix: the kernel's own record (`KERN_PROC_PID`, which every user may read) where the longer
  reading is refused, and the short record, which is never refused, for the process table. Over 577 processes that both describe, start
  time, parent, group and state were equal. The table got cheaper: 1.49 and 1.51 ms before, 1.20 and 1.29 ms after, for 50 trees of 21
  processes (release build).
- **F517801 (Low, race): a session's cleanup looked once.** A member that started a child after the look and before its own `SIGKILL` left
  that child running. With a member that starts one child a millisecond, 4 and then 3 of 30 ends left one; with one in 10 ms, 0 and then 2 of 30;
  with none, 0 of 5 both times. Fix: look again until no live member is left, at most 8 times, 1 ms apart, and not after a look in which
  every signal was refused. After it: 0 of 180 in three runs.
- **F517802 (Low): a disk over 16 TiB was read wrong.** macOS counts the blocks of a `statvfs` in 32 bits. A sparse 20 TB volume was said to be
  4.4 TB, twice; a 10 TB one beside it was right. Fix: `statfs`, which has 64 bits. After it: 22.0 TB (20 TiB), three times. The types hold it:
  the fields are taken as `u64` with no conversion, so there is no test of its own.
- **F517804 (Medium): on macOS the keeper could wait for a killed agent for good.** A killed program stays in the exiting state while its terminal
  holds output nobody reads; `kill_and_reap` waited without reading, on the keeper's only thread. Not collected after 12 s in 4 of 4 runs, one
  line of output was enough; 13 ms for an agent that wrote nothing. **In use** it took a node that is alive and hangs: `agora down --agents` on a
  scratch home left the keeper and agents in 3 of 5 cases with a frozen node, and said they were stopped; with the node running, stopped or killed it
  ended clean, 14 of 14, because the keeper reads by itself once the node is gone. Fix: it reads while it waits, marks the agents as ending so that they
  leave when asked, and hands one that has not ended after 5 s to a thread, with a line in its log. The command looks itself whether an agent still runs before it says so. After it: 10 of 10, five with the node frozen.
- **F517805 (Low): the same in a node that runs a terminal itself.** Dropping one that a program fills, while someone holds its control, did not
  return in 10 s in 6 of 6 runs; 1 ms after the fix. Shown on the platform functions only.

**Regression tests**, in `macos.rs`: `a_setuid_program_of_the_person_is_not_taken_for_gone` (red with the record left out, and its session part red with
the start time the old code gave), `the_kernels_record_agrees_with_the_longer_reading`, `a_sessions_members_are_looked_for_until_none_is_left`; in `jobs/left.rs`
`a_round_is_the_last_when_only_refused_processes_are_left`; in `unixhold.rs`, `unix.rs` and `hold.rs`
`a_killed_agent_with_unread_output_is_collected`, `a_child_that_does_not_end_is_collected_later`, `dropping_a_pty_whose_control_is_still_held_does_not_hang` and
`agents_asked_to_end_leave_though_nobody_reads_their_terminals`, and in `hold_node.rs` `down_agents_does_not_call_an_agent_stopped_that_still_runs`. The rates of
F517801 come from a test that is not in the repository.

## Looked at and dropped

- **`ttyname` answers in one buffer for the whole process,** so two threads could read each other's terminal name, and a confined agent's profile
  opens the terminal by that name. Not reachable now: a start holds `SPAWN_LOCK` around it, and the holder checks starts on one thread.
- **`HeldTerminal::drain` held up by an agent that never stops writing** (F517803): it came back within 4 ms, 18 of 18.
- **A pid given out again between look and signal:** closed by the audit token where one can be held, else a check of the start time on both
  sides; the rows in [follow-ups](../backlog/follow-ups.md) stand. A setuid program gives no token, so it takes the second way.
- **Descriptors a started program inherits:** the known rows stand; nothing new was found by reading.

## Who waits for a process to be gone

Programs that really run as another user (what `sudo` starts) are now seen where they were not, and the person may not end them. agent-305 asked
whether anything now waits for them. Checked by reading:

| Caller | Now |
|---|---|
| A session's cleanup (`kill_session_members`: a held terminal's end) | The new loop would have looked 8 times (about 8 ms); it stops after a look in which every signal was refused, and leaves one line in the log |
| What a killed node's jobs left (`jobs/left.rs`, `end_one`, as a node starts) | Would have gone 5 rounds of 20 ms for each such job, where it found nobody before. Now it stops when only refused processes are left: one round, and a second when something else ended beside them |
| A job's end (`jobs/run.rs`, `end_with_apart`) | One pass, waits for nothing |
| An adapter's end (`launch.rs`, `end_processes`), a browser's Close (`browser_notice.rs`) | One pass, waits for nothing |
| Ending the process this one started (`kill_process_tree`, `reap_session_leader`) | Waits for its own child, by the child's own state, not through these readings: unchanged |
| `agora down`, updates, the hub's tunnels, standby, workspace claims (`frontdoor.rs`, `supervise.rs`, `hubcli.rs`, `standbyrun.rs`, `workspaces.rs`) | Ask only for a recorded pid with its start time, of Agora's or `ssh`'s own processes: unchanged |
| An agent that outlived its node (`ledger.rs`, `stop_survivor`) | One whose own process runs as another user is now recorded, so it is said to be still running, which is true, and Stop answers an error at once. Before it was forgotten |

## Limits

- The refusals are shown with stand-ins only. No program that the person may not end could be started here without a password: `top` and `login`
  are setuid root, but keep the person as their real user, and `SIGKILL` on them was allowed.
- **The clock stays open.** A start time is wall-clock time, written once when the process starts. Setting the Mac's clock or letting it sleep was
  not tried.
- A program that really runs as another user (what `sudo` starts) is now seen in the tree, but the person may not end it, and its memory and
  CPU time still cannot be read, so they count as nothing.
- `sudo` itself was not tried, only `top`. A real agent with such a program was not run; the tests act on the platform functions.
- Linux ended a session in one look too; agent-304 measured and fixed that (c684607fa).
