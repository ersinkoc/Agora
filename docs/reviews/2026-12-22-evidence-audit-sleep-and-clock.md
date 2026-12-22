# Evidence audit: a machine that slept, and a clock that is set

2026-12-22, mac/agent-36, on d75a9fa13, macOS 27.2. Finding numbers F517950 to F517979. The question: what does a sleep, a network that
goes and comes back, or a clock moved by hours do to timers, grants, jobs and links?

**How it was tested.** While macOS sleeps, a process's monotonic clock (`Instant`, tokio's time) stands still and the wall clock goes on.
A small library, loaded only into scratch nodes started for this, moved their wall clock 8 hours ahead and left the monotonic one alone.
No machine was put to sleep and no system clock was changed, so what macOS itself does to sockets and Wi-Fi at a wake was not seen.

## Findings

| | What happened | Severity | Now |
|---|---|---|---|
| F517950 | A node out of its hub's reach for more than 5 minutes waits up to 30 s between dials, and one dial that gets no answer takes 25 s. A sleep cut neither short: a laptop closed away from the network and opened at home was Offline for about 20 s more. | Low | It gives up the old dial or wait and dials at once. |
| F517951 | A used one-time signature (a signed action, good for 2 to 15 minutes) was forgotten once the clock had passed its end. If the clock read ahead, another action was signed, and the clock was set right within those minutes, the first was accepted again. | Low | The 256 that ended last are still known as used. |
| F517952 | After the clock was set back by hours, the window showed no notification, played no sound and held its dialog back until the clock had caught up, also when an agent needed the person. | Low | A last time that is still to come counts as long ago. |
| F517953 | One look at a clock that read weeks ahead deleted for good the chat history of ended agents (30 days) and the record of ended and interrupted agents (14 days), at the node's start too. Job logs (1 day) went by the same rule. | Medium | The clock must first have run evenly for 15 minutes; a start is only the first look. |
| F517954 | An agent whose lease on a shared project ended without its doing (another agent took the paths after a sleep, or the hub was out of reach past its end) was told nothing and could go on editing. | Low | One notice in its inbox: the paths, and who holds them when the hub says so. |

**F517950, measured** with a real hub and six nodes in each run, the hub away for 7 minutes. Seconds until a node was linked, from the
moment the hub was back:

| | Woke at that moment | Did not sleep |
|---|---|---|
| Before, the address refused | 18.1, 18.2, 18.2 and 19.5, 19.8, 23.5 | 14.3 to 18.5 and 1.7 to 26.4 |
| Before, the address was silent | 20.4, 25.3, 26.6 | 20.2 to 27.8 |
| After, refused | 0.1, 0.1, 0.2 | 10.8 to 20.7 |
| After, silent (two runs) | 0.1 to 0.2, all six | 1.1 to 48.6 |
| The reviewed code, refused and silent | 0.1 to 0.2, all six | 3.0 to 13.4 and 25.7 to 31.0 |

A node that slept while linked was back at once before this change too (its log says `Suspended`).

**F517951** needs someone who kept the signed action, such as a hub that was taken over, and a clock that is set right within its minutes.
Refusing everything that ends before the latest forgotten end was considered and not done: a machine whose clock once read a year
ahead would then refuse every signed action for a year.

**F517952**: three hours back, an hour after the last one: 7,215 s to wait for the browser's notification, 7,202 s for the app's, 7,201 s for
a sound, and the dialog held. Red twice, then 0 three times.

**F517953**, on a real node whose clock read 40 days ahead at one start: a history written that minute and an agent that ended an hour before
were gone, twice; beside it, with the clock right, both stayed. With the final code both stayed, three times. The job log is shown by a unit
test only: that node ran no jobs. A clock that stays wrong for more than 15 minutes is still believed. A clean-up that was due too early is
done as soon as the clock is trusted, so a laptop that is awake for 25 minutes at a time still cleans up (agent-305's review).

Tests: `a_wait_between_dials_ends_when_the_machine_wakes` (`uplink_client.rs`), and in `grants/nonce.rs`
`a_used_nonce_is_known_after_the_clock_read_ahead_and_was_set_right` and `ended_nonces_are_bounded_and_do_not_count_as_live`.
`a_dial_is_given_up_when_the_machine_wakes_but_not_a_connection` for a hanging dial; `steady_clock.rs`, and the clean-ups' own tests, for
F517953; `attention.test.ts`, `desktopNotify.test.ts` and `sounds.test.ts` for F517952.

## Read, with nothing to fix

- **A job's time limit** runs on the monotonic clock: the hours asleep do not count.
- **What is left of a job** is ended by start time. With the clock set back, nothing is taken for the job's and nothing is ended.
- **The supervisor's** restart window and waits, and a standby's silence count, are monotonic.
- **A lockout or rate limit on the hub** follows the later of the two clocks (`ratchet.rs`).
- **The window** dials again when the network is back, or it is shown or focused, and otherwise every 5 s at most.
- **A Wi-Fi switch while awake** is noticed after at most 25 s of silence, as `SILENCE_DEADLINE` says.

## Open, for a decision

- **The hub's lease gate** (ADR-0086 Amendment E) can let the hub serve for up to its next look, a second, after a wake. No release build
  can turn automatic takeover on. Read, not run.
- **A grant lasts longer by as much as the clock is set back** (at most 8 hours by its own terms). Its end is a wall-clock time.

## Not done

A real sleep; a real change of network; the clock of the hub or of the window's own machine being set; the real-node runs on Linux and
Windows (there the whole test suites ran). Files read in part: `uplink_client.rs`, `grants.rs`, `jobs/run.rs`, `jobs/left.rs`, `standbyrun.rs`, `transcript.rs`, `live.ts`. Read whole:
`grants/nonce.rs`, `ratchet.rs`; `lease_watch.rs` without its tests.
