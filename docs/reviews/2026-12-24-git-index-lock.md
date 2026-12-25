# A Git read can leave an index lock (t-14204)

On 2026-12-24 the Windows checkout on WHITE had empty `.git/index.lock` files, at
03:22:13, 04:04:12, 04:57:49, 05:06:03 and 05:47:11 local time. No process was identified as their creator. For the first two, the node log had last changed at 03:13:25. Neither agent could place an index write of its own at either instant.
A lock alone cannot establish who left it. Each empty lock was preserved under a new name after checking for an active owner.

At 06:23:15 a separate occurrence was observed directly. A Windows Restart Manager query on the
single lock path identified a Git process descended from a Claude Code session. Both Git processes
exited and the empty file remained. The owner of that session reported no manual Git command then.
The specific command and the reason it exited are unknown. This change only addresses the node's
own commands. Other Git clients can leave locks independently.

## What the node runs

- The status and file screens run porcelain `git diff` against HEAD or the empty tree. This includes
  the short statistics, patch, raw list with line counts and the raw list used to find unreadable files.
  Git may refresh the index when a tracked file has a new timestamp but the same contents.
  `GIT_OPTIONAL_LOCKS=0` keeps `status` from refreshing it but did not stop these diffs.
- `run_until` and the capped readers kill the child on a deadline. The capped readers can also kill
  it after reading enough output. A normal exit can clean up Git's lock. A forced exit can leave it.
- `ls-files`, ref and log reads do not need a refresh of the checkout index. The node does not run
  `describe --dirty` or `stash create` to read changes. Adding a worktree checks out a separate index.
  Removal uses the node's checks and `worktree remove --force`. A clone has its own new destination.
  Commands typed by the person or a coding agent are outside this change.
- With `diff.autoRefreshIndex=false`, the raw names included two touched files as well as the one
  real edit. An unchanged binary can look like an edited binary to the line counter. Filtering by
  line count would lose real changes.

## What changed

Only a porcelain diff gets a private `GIT_INDEX_FILE` in the node's data folder. The source is the
pinned checkout's own admin folder, including for a linked worktree. A new split base is disabled.
When the source already uses a split index, Git still updates the shared file's modification time to
keep it alive. This also happens on `status` and `ls-files`. No shared file contents need to change.

A second reader gets a separate temporary copy. An interrupted or truncated read discards its copy
and lock. The node retains at most 64 idle copies totalling at most 128 MiB. A source larger than
64 MiB is streamed again on each read. A copy preserves the source index time for Git's same-tick
checks. Reuse compares the file and directory identities, size, modification time and a digest over
all bytes. A new index published during a copy gets up to two retries within the deadline. The last
complete view can still serve that one read. A partial copy cannot. A copy failure is reported as a
failed read, never as an empty list. The next node start sweeps old files left by earlier processes.

## Measurements

On Windows with Git 2.56.1, two scratch repositories had 420 tracked files whose times changed.
Killing Git while it held the lock left an empty file in all six trials covering the short count,
raw names and patch. Ordinary status without the node's environment and an explicit add could also
leave one. Neither form of status with optional locks off took the lock.

On a busy WHITE, ten raw lists with one real edit and 5,000 touched files took 3.98 s with the
original index, 15.73 s with a new copy each time and 6.06 s reusing the refreshed copy. At 20,000
files the totals were 7.88, 60.08 and 6.24 s respectively. This experiment measured Git and file
copies. It explains the cache, not a speedup over Git.

## Checks with the node

On WHITE, the Windows debug driver called `changed_paths` continuously beside 200 rounds of
`git add` followed by `git commit` in each of two new local repositories. With a 209-byte index
and a 16,779,541-byte index, all 400 rounds passed both before and after the change. All 105 reads
before and 157 reads after included the known edited file. The Windows reader shares the handle for
read, write and delete. For an index up to 64 MiB the handle closes before hashing and writing the copy.

The regression test failed on Windows, Linux and macOS before the change. With the change, the
test that stops a real Git while its private lock is present passed on Windows and macOS.
The next read completed without a leftover lock. In a separate Linux deadline experiment on
the third draft, 67 of 200 calls with a 16.8 MB index and 59 of 200 with a 67.6 MB index left a
lock before the change. None of the 400 calls left one after it.

For a quiet index with one edited file, the table gives median milliseconds per `changed_paths`
call after one warm-up, ten samples per case. The large fixtures use skip-worktree entries to
vary index size independently of working folder I/O. The Linux release numbers are two runs on
blackview of the second draft. The Windows debug numbers use the fourth draft in an A/B/B/A order per size after load
changed during the first sequential comparison. Other projects were active on WHITE. Even the two
large-index controls differed by over four times, so those timings cannot isolate the copy cost.

| Index | Linux before | Linux with copy | Windows before | Windows with copy |
| --- | ---: | ---: | ---: | ---: |
| 209 bytes | 6.5 / 6.3 | 6.3 / 6.4 | 3,792 / 1,497 | 2,067 / 2,320 |
| 1.0 MB | 9.9 / 9.8 | 10.5 / 10.5 | 3,094 / 3,023 | 3,183 / 3,043 |
| 16.8 MB | 84.5 / 84.0 | 87.0 / 87.7 | 3,771 / 1,677 | 2,333 / 1,713 |
| 67.6 MB | 476.0 / 475.9 | 505.0 / 498.2 | 7,152 / 1,617 | 4,289 / 1,750 |

## Commands in an agent session on Windows (t-15472)

On WHITE on 2026-12-25, in a new local repository with Git 2.56.1.windows.1, one tracked file
had a staged edit, another an unstaged edit and a third only a timestamp change before each read.
We compared the index bytes and modification time before and after each command, ten times each.

| Git command | Runs that changed the index |
| --- | ---: |
| `git status --short` | 10 |
| `git --no-optional-locks status --short` | 0 |
| `git diff HEAD` | 10 |
| `git --no-optional-locks diff HEAD` | 10 |
| `git -c diff.autoRefreshIndex=false diff HEAD` | 0 |
| `git -c diff.autoRefreshIndex=false diff --raw HEAD` | 0 |

Both status forms listed the two edits. All three patches showed the same edits. The raw list
also named the touched file. No command left a lock behind. The test did not measure transient
locks or identify the command in the original session. The [manual](../manual/files.md) gives
per-command options. No settings changed for the machine or for agents.

At 06:23:15 on 2026-12-24 the observed process chain was Git (69712), Git (19536), Claude Code
(29448), terminal keeper (19584). Both Git processes had ended by 06:25. Later, at 20:34:01,
the owner of another empty lock was unknown. With no Git running in the checkout and after an
exclusive open, the file was preserved as `.git/index.lock.stale-20261224-203401-agent170`.
