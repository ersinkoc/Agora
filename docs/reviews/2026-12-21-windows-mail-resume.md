# Windows mail resume limits after a restart

On WHITE, Rust 1.99.1, commit `ed13fa960` (t-12307), all six tests in
`cargo test --locked -j2 -p agora-node --lib mail_resume::` passed. They include
`a_clock_set_back_keeps_the_resume_bounds_through_a_restart` and
`seeded_resumes_count_against_the_bounds` from [F2691](2026-12-12-evidence-audit-node-sidecar-files.md).

Two additional local tests called the built library's `MailResume::seed` and `bounds` with injected times.
The machine stayed up. With 795,421,546 ms of uptime reported by Windows, subtracting that duration plus
60 seconds from `Instant::now()` still returned `Some`. Uptime alone did not identify the lower bound of
`Instant` on this machine.

- For times the clock could place, three resumes for one agent and one each for seven others, all ten minutes
  old, blocked that agent and a new agent for the remaining 50 minutes. Both could resume at 3,000,000 ms.
- To exercise the fallback, find the largest whole number of seconds that `checked_sub` accepts from a fixed
  `Instant` by binary search. Use the resulting instant as `now`. Here it was 667 ms from the lower bound,
  and subtracting one second returned `None`. Seed one agent with resumes aged 1,000, 60,000 and 3,599,999 ms
  and seven others with one each aged 30,000 ms. The first agent hit `resume_budget` and a new agent hit
  `machine_budget` through 3,599,999 ms after seeding. Both could resume at 3,600,000 ms. A control agent
  with three entries already an hour old could resume before the seven others were added.
