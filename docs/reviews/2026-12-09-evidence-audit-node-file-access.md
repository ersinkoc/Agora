# Evidence audit: the node's file access for windows (t-5149)

Date: 2026-12-09. Baseline: `5aad8f919`. Roadmap: M1.5, review debt. Machine: gmktec-ubuntu, Linux 7.0.0. Windows is covered
by a committed test that every OS runs (below); a by-hand `ci.yml` runs it on `windows-latest`.

## Question

Can a window reach a file outside a worktree, take more than the read limits allow, or make the node hang, through the
commands it sends? Can a member or a viewer reach a file command they may not use?

Commands a window can send to a node's files:
- `files.list`, `files.read` and `files.watch`;
- `git.diff`, `git.status` and `git.log`.

`files.write` exists in the schema but the node answers `protocol.capability_missing` (ADR-0080). There is no rename, delete,
upload or drop-to-node command. A desktop file drop pastes a quoted path into a terminal; see
[the drop audit](2026-12-04-desktop-file-drop-audit.md).

## Method

- **The real node.** The proofs used a real node and a real hub route. Agents were `sh` sessions. The proofs ran in an export
  under `~/.cache` with its own target. Evidence and the ledger are in the ignored `.temp_files/`.
- **F2480, the node's file commands.** The proof reached the files through the node's control socket (`tests/control.rs`). It
  tried these paths:
  - paths that climb out: `..`, absolute paths, `%2e` and `%2f`, backslashes;
  - Windows names: `CON` and `::$DATA`;
  - a NUL in the name, and `~`;
  - links to a file, a folder, `/dev/zero` and `/`, and links through a subfolder;
  - a tracked file swapped for a link out.

  It also checked the read limits: a read over 512 KiB, a FIFO, and 1 GiB of untracked files. It checked the watcher behind links
  and `files.write`.
- **F2481, the hub's routing.** The proof used `Scope::command_allowed` and `users::viewer_may`, as the hub's route uses them.
  It sent a member's and a viewer's file commands to:
  - another project's worktree;
  - another machine;
  - an unknown id, a qualified id and an empty id.

  It also sent a viewer's write to their own worktree.
- **F2482, the time a diff takes.** The proof grew a tracked file to 2 GiB as a sparse file, so no disk space was used. It
  measured one `git.diff` through the node, against the hub's 30 s `COMMAND_DEADLINE`.

## Results

| Proof | Result |
| --- | --- |
| F2480 | Not reproduced, 2 of 2 runs. Every path outside the root was refused, and no outside name was listed. The FIFO answered in about 1 ms. Reads over 512 KiB answered `files.too_large`. The watcher named only names inside the root. `files.write` answered `capability_missing`. |
| F2481 | Not reproduced. Every command outside the person's own worktrees, and a viewer's write, was refused as forbidden. The controls were forwarded. |
| F2482 | Confirmed and fixed (below). |

The swap race between the check and the use is already covered by `a_folder_swapped_for_a_link_after_the_check_is_not_listed`
(`files.rs`, audit F1011). It was not rerun.

## F2482. A diff of a huge changed file outlived the hub's wait and left git running

To write a diff, git hashes the whole changed file. `git_capped` limited the bytes it read from git, but not the time it waited.

Before the fix, the measurements were:
- **Through the node:** a tracked file grown to 2 GiB took 32.26 s. The hub gives up at 30 s, so the window gets no answer. The
  control, a small change in the same worktree, took 35 ms.
- **Plain git at normal priority:** 1 GiB took 7.26 s and 3 GiB took 27.8 s.

The node kept waiting after the hub had given up, so every retry from the window started one more git.

**The fix.** The node now gives a window's `git.diff` 25 s (`WINDOW_GIT_TIME`, under the hub's 30 s). The time covers the diff's
text and its list of names together. When the time runs out, the node does two things:
1. It kills git and reaps it. Killing git alone is enough: the hardened diff starts no program of its own, so no other process
   holds the pipe.
2. It answers what git wrote by then, with the existing `diff_truncated` and `paths_truncated` fields. There is no new code and no
   schema change.

The protocol spec's `GitDiffResult` paragraph describes the time limit.

**Evidence:**
- **Red:** `a_windows_diff_stops_git_at_its_time_bound_and_says_it_was_cut` (`git.rs`) bounds a diff of a 2 GiB sparse tracked
  file at 300 ms. With the bound ignored, the test failed after 35.88 s. With the fix it passed in 0.37 s, 3 of 3 runs.
- **Through the node:** the unchanged proof answered in 25.01 s. The verifier passed 3 of 3 runs, with these results:
  - a small change: answered in full in 27–44 ms;
  - 2 GiB: answered in 25.007 s, marked as cut, with no window git left running;
  - a diff of the small file beside it: answered in full in about 33 ms;
  - an immediate retry: bounded again, with no git left running.

Fix: `82b38b28d`, reviewed by agent-204. The counts of `git.status` and of the node's status refresh hash the same file (7.6 s with
1 GiB files); t-5165 bounds them too: `git.status` at 25 s, answered as `node.timeout`, and the refresh at 10 s, keeping the last
counts and resting that workspace 12 rounds.

## Windows names, kept as a test

The F2480 cases only meant something on Linux as strings. Some of them, `..` with backslashes, device names, alternate data
streams and a junction out, are real paths on Windows. `names_that_lead_elsewhere_on_some_system_stay_inside` (`files.rs`) keeps
them for every OS:
- the folder link out is made with `agora_platform::link_dir`: a junction on Windows, a symbolic link elsewhere;
- nothing outside the root is read or listed;
- a secret file's content never comes back.

## Validation

- `cargo test -p agora-node --lib`: 1,440 passed, 11 ignored.
- Control tests: 53 passed; `git_helpers`: 3 passed; `node_git_outside_folder`: 9 passed.
- `cargo clippy -p agora-node --all-targets -- -D warnings` is clean. `cargo fmt`, `git diff --check` and
  `scripts/check-docs.sh` pass.

## Boundaries

- **Timings under load.** gmktec ran at load average 10–20, at nice 19. Unloaded, the 30 s limit is crossed at about 4 GiB.
- **Windows not run here.** The Windows cases were not run on a Windows machine in this round. They run in `ci.yml` on
  `windows-latest`.
