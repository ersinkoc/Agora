# Sleep and wake: which clock each timer uses

2026-12-24, mac/agent-36, on d83ce9653, card t-14148. The question: which timers mean time on the wall, which mean time awake, and is any
of them on the wrong clock? This builds on [the audit of sleep and clocks](2026-12-22-evidence-audit-sleep-and-clock.md) (macOS), [its
Linux table](2026-12-23-sleep-and-clock.md) and [half-open links and sleep](2026-12-22-half-open-links.md), and does only what they left.

**How.** Read in the code; the faults are shown by unit tests that are given both clocks. No machine was put to sleep, no clock was
changed and no running program was tried. Rust's `Instant` stands still while Linux and macOS sleep; Windows was not looked at.

## The table

| Timer | Clock | Should be | Verdict |
| --- | --- | --- | --- |
| Claims on files (leases) | the one that ran further (`LeaseClock`) | wall, never back | right |
| Link to the hub: ping, 25 s of silence, waits between dials | awake, and a jump of the wall clock redials at once (F517950) | both | right, earlier audits |
| A standby's silence count | both are given to `SilenceWatch` | both | right, not studied again |
| Approvals, typing grants, start grants | wall, and an awake limit beside it | the earlier of the two | right, second audit |
| A job's time limit | awake | awake: the job did not run either | right, first audit |
| A machine's look at its own certificate, every hour | awake; the end of the certificate by the wall | either: an hour awake is short beside its window | right |
| Limits on waking an agent for mail | awake | either: it allows fewer wakes, never more | right, third review |
| `inbox_wait`, `ask` | wall | wall for a sleep: the wait ends right after the wake | right for a sleep; see "left open" |
| Clean-ups by age | wall, once it ran evenly for 15 minutes | that | right, first audit |
| **The hub's look for a new release, every 6 h** | due by the wall clock, waited for awake | wall | **wrong, fixed** |
| **`update.auto`, every 6 h** | awake | wall | **wrong, fixed** |
| **The agent list from the hub, daily** | awake | wall | **wrong, fixed** |
| **The hub's certificate round, daily** | awake | wall | **wrong, fixed** |
| The hub's model prices, daily | awake | wall | wrong, left: only prices are older |

## What was wrong

- **A wait of hours stood still while the machine slept.** On a laptop used for an hour a day, a look "every six hours" came after six days
  (the test's own words before the fix: `6 h awake, 144 h in all`), and the daily certificate round after 24. The hub renews its own
  certificate from 30 days before its end, so one awake for less than about 48 minutes a day could miss that window; that is arithmetic,
  not something seen. Low: a restart of Agora looks again, and "Check now" always worked.
- **One wrong clock could put the hub's look off for as long as it had been ahead.** The time of the last look is kept in a file. Written
  while the clock read a year ahead, it put the next look a year off at every start after the clock was set right.

Now `agora_core::steady_clock::LongWait` ends such a wait by whichever clock ran further, looked at every 5 minutes, so the look comes
within 5 minutes after the wake. A last look that is still to come counts as now. The cost is one short wake-up of a thread every 5
minutes for each of the four.

**A look that fails because the network is not up yet**, which is now likelier just after a wake, comes again soon: `update.auto` and the
agent list after 5 minutes (they did already), the certificate round needs no network, and the hub's release check, which waited its
whole six hours again, now tries up to three more times, 10 to 20 minutes apart.

Tests: `a_wait_of_hours_counts_the_hours_asleep` (`steady_clock.rs`), `the_first_check_after_a_start_waits` and
`a_check_that_reached_no_host_comes_again_soon` (`releasecheck.rs`); each red with the old rule.

## Left open

- **Note of 2026-12-24 (agent-169, t-14364): on Windows the table's "awake" is wrong.** Rust's `Instant` there is
  `QueryPerformanceCounter`, which counts sleep, hibernation and connected standby, so every row this table calls "awake" was a wall
  timer on Windows. For a job's time limit (and a flow check's, and an agent package's check) that ended at the wake work that ran
  minutes: a job given an hour that ran five minutes before a nine-hour sleep was "timed out". Those limits now use
  `agora_platform::awake`, which on Windows reads the unbiased interrupt time. The other "awake" rows are right or harmless on
  Windows too: link silence and dial waits notice the sleep at once, approvals and grants take the earlier clock, mail-wake limits
  allow more wakes and never fewer, the hourly certificate look is short beside its window.

- **`inbox_wait` and `ask` last longer by as much as the clock is set back** while they run. A message or an answer still ends them.
- **The price list** (above): `agora hub prices show` can name a next time that has passed.
- A real sleep, the four callers in a running program, and Windows.
