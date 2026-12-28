# Review screen (diff and merge)

Opened from Changes in the main window. Review the selected workspace's changes against HEAD. For an explicitly isolated
worktree, branch review can also compare against its base. Shared folders have one shared diff; do not attribute it to one agent.
Non-Git folders have files and sessions without a Git diff/history view (ADR-0052).

In **Changes**, expand **Show files** on a workspace to see each changed path, its added and removed lines, and the workspace totals.
The list marks binary files separately. When only some line counts are available, the totals cover the files with readable counts.
Opening the workspace row brings up the full review.

- Header: agent, kind, node, branch → base branch, commits ahead/behind, test status if reported.
- Left: changed files list with +/− counts, grouped by directory; filter by status.
- Center: side-by-side or unified diff; syntax highlighting; collapsed unchanged regions.
- Inline comments on lines become a prompt to the agent ("Send feedback to agent"), delivered through its
  integration level.
- Actions: Request changes (prompt agent), Merge into base (fast-forward, squash, or merge commit; policy
  default per project), Rebase on base, Open in editor (local node only), Discard worktree (confirmation).
- Conflicts: if two agents' branches conflict, show both and offer to hand the conflict to an agent.
- Multi-agent view: compare several agents' branches for the same task side by side and pick one.

Branch merge/rebase/discard actions described here are reserved for explicitly managed worktrees. Existing user-owned folders
never offer worktree cleanup or branch deletion as a session action; stopping an agent preserves their files and branch.

## Built today (web)

The review screen opens from an agent's "files changed" chip, from Changes in Details, and from a closed agent's summary
(`apps/web/src/components/ChangesView.tsx`, read-only):

- Left: the changed files grouped by folder (folders fold), each with a status letter (changed, added, deleted, renamed) and
  +/− counts; filters by status with counts, and a filter by name. Keys: `j`/`k` (or arrows in the list) move between files,
  opening a folded folder they reach.
- Right: one file at a time, unified or side by side (remembered per browser), line numbers on both sides, the changed part
  of a changed line marked, long lines wrapped on request. A new or deleted file is one column. A rename shows the old name;
  a binary file, an empty one, or one whose name or permissions alone changed, says so. A file that became a link (or the
  other way round) is one changed file with its old and new lines; a link or a submodule has no "rest of the file" to show.
- Unchanged lines between hunks are folded. "Show N unchanged lines" or "Whole file" reads the file as it is now
  (`files.read`) and shows them only while it still holds the diff's new side; otherwise it asks to read the changes again.
  The file's own diff is read again to catch a change inside a folded region, except for a renamed file: a diff of the new
  name alone cannot pair it with the old one, so only the diff's own lines are checked, and a change made since inside a
  folded region of a renamed file goes unnoticed. A read that completes after the changes were read again is dropped.
- The diff is what the machine had when it was read. It is not swapped under the reader: when the count of changed files or of
  their lines, the last commit or the agent's state moves, the window reads it again in the background (not again once that line shows), and a line with "Read the changes again" says that the files
  changed. An empty list, and one that could not be read while the machine was away, is read again by itself.
- A changed file its machine cannot open (another user's, no read permission, held by a program) is listed without lines, and the
  notice says why; the other files are shown as usual.
- A diff the node cuts at 512 KiB says so. A machine that names every changed file (ADR-0071) gets each one in the list: the
  files the text does not reach (or new files past the 50 the text shows) are marked "not read" in place of their counts, the
  notice says how many of how many have no lines here, and the screen opens on a file it could read. Picking one says why it has
  no lines and offers "Read only this file" (`git.diff` with its path); once read, the list counts it; when the file
  alone is too large too, it says so. A binary one says it is
  binary. A copy shows as added and a change of type as changed. The cut-off last file can be read on its own the same way. From an older machine, with no names, the notice says how
  many files were read and at least how many of the files the machine counts are not listed (the node counts an untracked folder
  as one path, so the number is a floor). Screens: `changes-unread-*.png`, `changes-unread-read-*.png`
  (`scripts/screenshots-changes-unread.mjs`).
- Very long files are drawn in parts ("Show all N lines"). Shown whole, past 3 000 rows, only the rows near the view are drawn,
  one line high each (1.25 rem, so they follow the text size) and unwrapped (scroll sideways; Wrap is off there), so neither
  "Show all" nor side by side holds the page. The part drawn before that is all in the page, so find, selection and copy reach every row of
  it; past 500 rows its unwrapped rows are in groups of 100 that the browser lays out only near the view. When "Show all" is pressed with
  the keyboard, the focus goes to the diff, where the arrow keys scroll.
- Lines that changed only from LF to CRLF (or back) look the same on both sides; a note says how many there are.
- Hidden and direction-changing characters (bidi controls, zero-width and other invisible characters: the one list of
  `crates/agora-core/src/hidden-characters.txt`) are drawn as escapes (`\u{202e}`) before highlighting, in the diff, its hunk
  headings and the file view alike, and a note says the file holds some, so a change cannot read differently from what it does
  ("Trojan Source", t-583 W001). A copy is the file as it is.

Syntax colours (highlight.js, loaded on demand; about 25 languages by file name) colour each diff line on its own (in
batches, so no task blocks the page for long; up to 512 KiB of lines), and lines of the file as it is now from a pass over
the whole file (up to 128 KiB) once it has been read.

Not built yet: base-branch comparison, inline comments to the agent, merge/rebase/discard, conflicts and
the multi-agent comparison. Unchanged lines of a file that changed again after the diff was read, or of a deleted file, would
need the file as committed (at HEAD); no protocol message reads a file at a revision yet.
