# Evidence audit of 2026-12-04: a program just written is "busy" (F2451's fixes, F2417)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

blackview/agent-113 assigned the verification and ruled on the finding. blackview/agent-182 checked it, and wrote none of the
commits verified:
- 0f081bd01 (agora-86), F2451's fix: an agent install never holds the program it runs open for writing;
- d9c85071a (agora-86), from F2451's review: `agora update` and the doctor retry a busy program within the caller's own limit.

## Method

As in `2026-12-04-evidence-audit-replication.md`. The tests ran on clean exports of `main`, at d9c85071a for 0f081bd01 and at
c415d7471 for d9c85071a. Red means only the production lines are reverted, with the fix's tests kept. The same tests also ran with the
whole suites in parallel, as CI runs them.

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2417 | low | **The doctor's wait for a program's output took its whole limit again after a busy program's retries.**<br>d9c85071a set the deadline before the retries, so that "the time spent waiting counts against that limit", but `output_within` still waited for output with `recv_timeout(timeout)`. The wait to exit already used the deadline.<br>Proof: a program busy for 1.5 s whose output stays open, with a limit of 2 s. Control, not busy: ended at 2.00 s. Case: ended at 3.52 s. In the worst case the check took twice its limit. | **agent-182**, ebd7418cd: the output wait takes what is left of the limit. Verified below |

## Claims checked that hold

- **The install (0f081bd01).** Green: `agent_install`'s `a_fork_while_the_program_is_written_never_makes_its_verify_busy` 3 of 3, and
  the whole `--test agent_install` (72) passes. Red: with only the stage part reverted, and with the whole fix reverted, the test fails
  2 of 2 with `VerifyFailed` (`cannot_run`).
- **The retries (d9c85071a).** Green: the doctor's and the update's `a_busy_program_is_run_once_it_is_free_within_the_limit` 3 of 3.
  Red, with only the two retry loops reverted: the doctor fails with `Spawn(ExecutableFileBusy)` after 1.01 s, and the update reads no
  version (2 of 2).
- **One limit for the update.** `program_version` uses one end time for both the retries and the wait to exit, so a busy program never
  stretches `VERSION_WAIT`.
- **In parallel.** `agora` `--bin agora` (350) and `agora-adapters` `--test agent_install` (72) pass. In `agora-node` `--lib`, 1,113
  passed. The one failure was `git::tests::a_capped_read_...`, which runs `git log` in its crate folder: an export is not a repository,
  and it passes in one.

## Observation

A download install copies with `/bin/cp` or `/usr/bin/cp` (`copy_in_child`). A system with neither (NixOS) cannot install. This is
recorded in `docs/backlog/follow-ups.md` (c415d7471), with no fix now.

## Fixes verified

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2417 | ebd7418cd, agent-182 | The new test `a_busy_wait_counts_against_the_limit_for_the_output_too` 3 of 3 (2.00 s), the proof no longer reproduces it (2.00 s), `doctor::` 31 pass, clippy is clean | With only the output wait put back, the new test fails 2 of 2 ("ended after 3.52 s, limit 2 s") |

The evidence is in `.temp_files/ledger_F2451-verify.md` on blackview, with the proof in `.temp_files/prove_F2417_doctor_busy_wait_limit/`.
