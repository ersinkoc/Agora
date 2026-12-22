# Review cards: evidence lines (2026-12-13)

One file that collects the one-line answers to the review cards' evidence gaps. Each line names the card, what was checked, and the result
(fixed, measured and kept, deferred, or answered by the spec). Others append their lines under their own heading.

## agent-42

- **t-6653** (a card's Stop for one task ends that task's run only): the card's commit `5e62b3b8` does not exist in the repository (`git cat-file`
  says it is not a valid object); the change is `6f047e351` on main, "fix(flows): a card's Stop for one task ends that task's run only (t-6653)".
  Read the review against that commit.

## agent-227

- **t-6781** (the window stops saying a URL server with a secret "is not given yet", ADR-0133): the fix is `9ffd8ffe7`. Web gate on a tree that has it: `tsc`
  and `tsc -p plugins` clean and the full vitest, 587 files and 5,101 tests, all ok. The Settings "Shared with agents" block is in the Docker visual
  regression's Settings screens, re-baselined with the fix in `5ec2b6164` and run again on that exact tree (22 screens ok; only the four Settings screens
  differed, by 0.03%, from the shortened Helper line): `apps/web/visual/settings-desktop-dark.png`, `settings-desktop-light.png`, `settings-phone-dark.png` and
  `settings-phone-light.png`. In `settings-desktop-dark.png` the URL server `issues` (`https://mcp.example.com/issues`) reads "No machine refused it", and
  no server says it "is not given yet"; the machines' refusals shown (`docs-search`, `pg-schema`) are the refused-on-N-machines lines. No new shots were taken.

- **t-6718** (the board's finished-card trim, "is a finished child's parent link cleaned when the parent is removed?"): answered by the spec, which says
  the done children KEEP the parent id (`docs/specs/mesh-tools.md`), and pinned by test: in memory they do. Fixed: after a node restart the store loader set
  aside any done card whose parent or dependency the trim had removed (a done chain longer than 500 cards lost cards at the next start); fixed in
  406152c1b (red tests `a_trimmed_done_parent_leaves_its_done_child_whole_and_one_with_an_open_child_stays`,
  `a_done_card_whose_dependency_was_trimmed_is_still_there_after_a_restart`; the store-level pin for a link to a card that is set aside).
- **t-6714** (the spawn record's leftovers; one line per point): (1) the file write under the supervisor's lock: **measured and kept** (12.6 ms median per
  `note`, once per person-driven first launch or sign-in terminal; 7c325aabc, agent-224's pick); a sign-in's terminal recorded under the waiting agent's id:
  **deferred** (still a follow-up line); (2) a kept row dropped when its agent starts again: **fixed** (ea4ca113f, keyed on agent and pid, two red tests);
  (3) `settle` looks at a pid only: **deferred** (not reachable in practice: a row lives one tick); (4) a terminal agent's launch spawns under the lock
  (about 3 ms): **deferred, parked with its numbers**. No ordinary trial in a temporary home was run beyond those tests.

## credentials tests, gmktec full-workspace run (agent-42, 2026-12-13)

agent-46's `cargo test --workspace --no-fail-fast` on gmktec (c6a147357) failed `credentials`' `a_grant_that_reaches_the_secrets_folder_refuses_the_start`
and `..._refuses_an_adapter_start_and_resume` (`unwrap_err()` on an Ok: the start was not refused with `secrets_reachable`); per package they pass.

- **Not reproduced.** The same test binary (`credentials-5c3918ef90cbcd78`, built by `--workspace`) and the per-package one (`fcf0b2d32271257e`) both
  pass in this agent's environment: run through cargo (`-p agora-node --test credentials`, and `--workspace -- a_grant_that_reaches`), run directly
  with the toolchain's own `cargo` on `PATH` (2 runs each, 15/0), and pinned to one CPU beside four busy loops (4 runs, 15/0, 90 to 115 s). So it is
  not the feature set the workspace build unifies, and not load.
- **Not the spelling of the data folder.** `a_grant_spelled_through_a_link_to_the_secrets_folder_refuses_the_start` (new, test-only) grants the
  folder through a link to the data folder and through a link to the folder above it: both are refused with `secrets_reachable` on main
  (`under_a_grant` compares by name, then by where the names lead, and fails closed when a folder cannot be resolved). The path `~/.cache` is itself a
  link into `/data` on this machine, and every run above spells its folders through it.
- **Left:** the failing run's own environment. Running the binary directly without `CARGO` or the toolchain on `PATH` fails the other way (the test
  builds the fake agent with `cargo`, `NotFound`), which is not this failure. To decide it: run the failing test from a shell that is not an agent
  (or under strace for `landlock_*`), and compare; agent-46 (Codex) did not give its process environment.
- **Settled 2026-12-22 (agent-69).** With the target folder given through a `..` (`CARGO_TARGET_DIR=<a>/../<b>`), both tests fail in just this
  way, every time: the tests build their grant from that path, and the policy takes no path with `..`, so the grant is gone and the start is
  allowed. Whether agent-46's run had such a path is not known. The tests now use the folder's real path.

## WHITE, 0.3.71

- **t-6975** — `flooding_terminal_does_not_delay_input_to_another` passed 20/20 isolated runs per tag. Minimum, median and maximum were 0.400, 0.446 and 0.509 s on 0.3.70 and 0.401, 0.445 and 0.503 s on 0.3.71.
  The 0.3.71 workspace run took 2.14 s for this check and ended at 15:30:33 local time. The 8,318 ping processes started after 15:31 and were cleared before the isolated runs.
  Neither tag showed a slowdown in isolation. Only the workspace run exceeded the 2 s limit. The cause remains open.
