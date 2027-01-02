# 0064. Workspace hygiene: shared first, worktrees cleaned, the disk never fills
Status: Accepted
Date: 2026-11-14
Accepted: 2026-11-14 (maintainer's explicit answer to a question listing each Proposed ADR with its summary and "approve as proposed": they ticked 0064, 0065, 0066, 0069, 0071, 0072 and 0074). The open questions' proposed answers stand.

Origin: the maintainer: "know that worktrees take disk space: weight the *shared* folder; and do not forget to delete workspaces when they are no longer needed, so the disk does not fill."
Amends ADR-0052 (selected folders; worktrees optional) only by adding clean-up; everything else in it stands.

## Context
ADR-0052 already makes the **selected existing folder** the default and a separate worktree an explicit option, but nothing cleans up after it: a worktree the node created stays on disk
after its agent ended, with its own build output (a Rust `target/` is 4 to 34 GB), and the maintainer's machine went from 24 GB free to 374 GB free by one manual clean-up of 119 old worktrees.
`remove_worktree` exists and refuses to lose work unless forced; no policy calls it.

## Decision
1. **Shared is the default everywhere and the window says so.** The start window keeps "Separate worktree" off by default and, when it is offered, shows what it costs ("needs about N MB of disk and a branch", from the folder's size) and when it is wise
   (two agents write the same files at once). Starting several agents in one shared folder uses leases (ADR-0039) to avoid collisions, as today.
2. **The node cleans up the worktrees it created, and only those.** A worktree is removed automatically when ALL hold: the node created it; its agent has ended (or the machine restarted and the agent is not resumable);
   it has **no uncommitted changes and no commit that exists nowhere else** (its branch is merged into the main branch, or pushed, or identical to its base); and a **grace period** passed (default 24 hours after the agent ended, so a person can still look). Otherwise
   it stays and is **listed as "workspace left behind"** with the reason ("has uncommitted changes", "branch not merged") and a button. The node never touches a folder it did not create (selected folders are never deleted), never forces, and logs every removal (`workspaces.log`).
3. **A person can always clean up by hand:** window: "Remove workspace" on a closed agent and "Clean up workspaces on this machine" (shows what would go and how much space, then asks); CLI `agora workspaces` (list with size, state, age) and `agora workspaces clean [--older-than 7d] [--dry-run]`. Removing something with unmerged work needs an explicit confirmation naming the loss.
4. **Build output is separate from the workspace.** A worktree's `target/`, `node_modules/` and similar can be removed alone while the workspace stays ("Clean build output": offered when a closed or idle workspace holds more than 1 GB of them, and automatically after the grace period for worktrees
   the node created); known patterns come from the manifest/project (`[workspace] clean = ["target", "node_modules"]`, defaults for Rust and Node projects), never guessed outside them.
5. **The disk is watched.** The node reports free space and the size of its workspaces; the window shows it on the machine ("12 GB free, workspaces 40 GB") and raises "Needs you" when free space is under a threshold (default 10% or 20 GB, whichever is larger) with the clean-up button in the card. Below a critical threshold (default 3 GB) the node refuses to create new worktrees and says why (starting in a shared folder still works).
6. **Limits for the node's own worktree folder:** a configurable cap (default 50 GB); creating a worktree over the cap triggers the clean-up first and refuses with a clear message if it is not enough.

## Open questions for the maintainer
- Grace period 24 hours (proposed) or shorter/longer?
- Disk thresholds: warn at 10% or 20 GB, refuse new worktrees under 3 GB (proposed).
- Should the node also offer to remove build output of SELECTED folders (not created by it)? (Proposed: only offer, never automatic.)

## Consequences
A workspace registry in the node (what it created, when, size, state), a clean-up pass (at start and periodically), `agora workspaces`, free-space reporting (a field in the node report: additive), window and TUI cards, `[workspace] clean` in the manifest format (additive), threat model note (the clean-up deletes files: it removes only what the node created, never forces, and keeps the evidence of every removal).

## Build status

Built without a schema change (roadmap M3.7, `crates/agora-node/src/workspaces.rs`):
- **Decision 2.** The node records every worktree it makes for an agent the moment git made it (its own worktree, a separate one for
  a selected folder, an adapter agent's), one owner-only file per worktree in `<data>/workspaces/`, with the Git folders and the
  `.git`, `commondir` and `gitdir` files as git wrote them. Only those are ever removed: a selected folder, a worktree a person made,
  one outside the node's worktree folder, or one made before this was built is never touched. A pass a minute after the node starts
  and then every hour removes a recorded worktree when no agent runs or waits to be resumed in it (or below it), it is still a real
  folder at its recorded place, its links still hold what git wrote, git reports no uncommitted change (untracked files included),
  no checked-out submodule and no commit that no other branch or remote has, every file git ignores there is regenerable build
  output or a cache (below), and the grace period passed (24 hours from when the
  node first saw it free or its last agent ended, whichever is later). Removal is `git worktree remove` through the node's existing
  checks, never forced; the branch is kept. Anything else stays and is listed as left behind with its reason (`changes`,
  `submodules`, `unmerged`, `ignored`, `links-moved`, `moved`, `git-failed`).
  On Windows a workspace with a file open in a program, or a program's working folder in it, stays whole and counts as `in-use`: git
  would delete a part of it and forget it (t-19520). One git has forgotten
  goes when no commit is on its branch alone, and every file left is on that branch as it is or in build output git ignores.
- **Ignored files** (the maintainer's decision, 2026-11-27: "if git ignores it and it is unimportant, delete it; if it is needed, keep
  it"). `git worktree remove` without `--force` takes files git ignores, so before removing, the node lists them (`git status
  --ignored=matching`). Only regenerable build output and caches may go: the folders `node_modules`, `dist`, `build`, `out`, `.next`,
  `.nuxt`, `.turbo`, `.cache`, `.parcel-cache`, `coverage`, `__pycache__`, `.pytest_cache`, `.mypy_cache`, `.ruff_cache`, `.gradle`,
  `target` beside a `Cargo.toml`, and the files `*.pyc`, `*.log`, `.DS_Store` (`DISPOSABLE_DIRS` and `DISPOSABLE_FILES`). Any other
  ignored path (`.env*`, `*.db`, `*.sqlite*`, keys and certificates, notes) keeps the worktree as left behind with reason `ignored`,
  and `agora workspaces` lists those paths. Every removal is a line in `<data>/workspaces/workspaces.log` naming who asked (`node`, `window` or `cli`, t-325), and
  the hub hears `WorktreeRemoved` (an existing message). An agent interrupted by a restart counts as in use while the ledger offers it
  (14 days), whether or not it can be resumed: stricter than the decision's "not resumable".
- **Decision 3, CLI.** `agora workspaces` lists each workspace (path, state, reason, size, how long free, branch; fixed tokens for
  scripts) and `agora workspaces clean [--older-than 7d] [--dry-run]` removes the ones nothing would be lost with, at once (a person
  does not wait for the grace period). It never removes work: removing a workspace that holds work stays a manual `git worktree
  remove`. While the node runs, the CLI asks it which agents run (`agent.list`) and refuses to clean when it cannot ask.
- **Two removers at once.** A clean-up claims a workspace by renaming its record (`rename_no_replace`) before it checks it, asks again
  who is in it after the claim, and the supervisor refuses a start or resume into a claimed workspace under its lock. The claim is
  stamped with when and by which process (pid and start time) it was made; another process gives it back only when it is over an hour
  old and its process no longer runs.
- **Decision 4, in part.** After the grace period, a left-behind worktree the node made has its `target/` (beside a `Cargo.toml`) and
  `node_modules/` (beside a `package.json`) removed once, only when it is a real folder at the top of the worktree that git ignores
  and holds nothing tracked.
- **Decisions 5 and 6, in part.** The node refuses to make a worktree when the worktrees it recorded hold the cap (as last measured)
  or the disk has less than the minimum free, with the existing `node.resource_limit` (`resource` = `workspaces_gb` or
  `free_disk_gb`, `limit` in GB), after waking its clean-up pass and letting it finish (decision 6, below). Starting in a shared folder still works.
- **Settings** (node policy file): `workspaces.clean = auto | off` (default `auto`; `off` only lists), `workspaces.grace_hours`
  (24), `workspaces.max_gb` (50; 0: no cap), `workspaces.min_free_gb` (3; 0: never refuses). A value not understood keeps the default
  (and switches automatic clean-up off) and is a line the node did not understand.

Not built:
- **Decision 5's free space and workspace sizes** are ADR-0136's (`NodeResources`, `NodeSnapshot`): its warning is a disk **low** under 10 %
  of its size or under 5 GB and **critical** under 3 GB, which replace this decision's "10 % or 20 GB".
- **Decisions 3 and 4, the window's commands** (schema approved 2026-11-30, t-325): `WorkspacesList` and `WorkspacesClean`, capability
  `workspaces.v1` (docs/specs/protocol.md, "Workspace clean-up"). The node answers them: the listing as `agora workspaces` sees it
  (with the size of each workspace's build output), and a person's clean-up of the named workspaces (`Workspaces::clean_chosen`,
  the same claims and checks as the node's own pass, no grace period), or of their build output alone, also from one that holds
  work. A path it did not record is refused before anything is touched (`workspace.unknown`). Over the hub each is signed by the
  owner's device, the clean-up over `workspaces-clean-v1` (shared vectors `schema/fixtures/signing/workspaces-clean-v1.json`); a
  project-limited device is refused. Removing a workspace that holds work is not part of it. The hub sends them only to a node
  that offers `workspaces.v1` and publishes it to windows. The web window has **Clean up workspaces** in a machine's More menu
  (docs/ux/main-window.md): what can go, what stays and why, the space freed, **Clean build output**, and a removal of exactly the
  paths ticked; a closed agent's **Remove workspace…** opens it for that agent's workspace alone. The terminal client has it too (5fdda649a, t-617): **Clean up workspaces on a machine…** and a closed agent's own removal.
- ~~**Needs a manifest-format change:** `[workspace] clean = [...]` (decision 4)~~: built as a node policy line instead (Amendment A).
- ~~Decision 1's cost hint in the start window ("needs about N MB of disk"); build output of selected folders (open question: only
  offered, never automatic) is not offered.~~ The hint is dropped and selected folders' build output is offered (Amendment B).
- **Decision 6, built (t-6763):** a start over the cap runs the node's own pass first. The refusal wakes it, and a start that holds no
  supervisor lock (an agent start through the node's control commands, `PreparedStart::make_worktree`) waits for that pass to finish, at most 20 s,
  then looks again once (`Workspaces::room_after_clean`); it is refused, with the same `node.resource_limit`, only when that was not
  enough. A start that holds the lock the pass needs (a selected folder's own worktree) and `workspaces.clean = off` are refused at once,
  the pass woken, as before. The pass is the node's own (its grace period and guards), so a workspace in use or within its grace stays.

## Amendment A: the owner names more build output in the node policy, not in a manifest or project file

Date: 2026-11-29. The maintainer left this choice to the developer ("pick as you see fit and go on", in chat, after the options were
listed); the developer chose the node policy.

Decision 4 said the build output patterns beyond the defaults come "from the manifest/project" (`[workspace] clean = [...]`). They come
from the node policy file instead: `workspaces.build_output = dist, .venv` (comma-separated folder names, at most 16, each 1 to 64 of
`[A-Za-z0-9._-]`, not starting with `-`, not ending in `.`, not `.git` in any case; repeats count once; an empty value names none, the default). A value
not understood keeps the default and is a line the node did not understand, as for the other `workspaces.*` lines.

Why not the other places:
- **An agent manifest** describes an agent kind, not a project's build: the same project is built the same way whichever agent works
  in it.
- **A file in the project** is in the very checkout the clean-up deletes from, written by whoever can write the repository (the agent
  working in that worktree, or anyone upstream of a cloned project), and its name would carry the product's name into people's
  repositories. The node policy is the owner's alone and outside every confined agent's reach.

What it changes and what it does not: the named folders are removed from a left-behind worktree the node made, after the grace period,
once, exactly as the defaults are and under the same guards (a real folder at the top of the worktree, not a link or a reparse point,
spelled at the top exactly as named, so a disk that ignores case never opens another folder for it, that git ignores and that holds nothing tracked; checked again right before removal with the worktree held in place; logged in
`workspaces.log` as `build-output-removed:<names>`). Unlike the defaults they need no project file beside them. The list does not widen
the ignored-files rule for removing a whole worktree (2026-11-27: only `DISPOSABLE_DIRS`, `DISPOSABLE_FILES` and `target/` beside a
`Cargo.toml` may go with it); once its build output is removed, a worktree whose other ignored paths are all disposable may later be
removed whole as before. No schema change; the window's clean-up buttons are still the schema step.


## Amendment B: build output of a selected folder is offered; the size hint and removing a workspace that holds work are dropped

Date: 2026-12-18. The maintainer's decision of 2026-12-13 (`docs/backlog/decisions.md`, seventh round, item 24 (b), t-6764): build the
"Clean build output" offer only, with no schema; drop the start window's size hint and removing a workspace that holds work.

- **Dropped:** decision 1's "needs about N MB of disk and a branch" in the start window, and decision 3's removal of a workspace that
  holds work with a confirmation naming the loss. Removing such a workspace stays a manual `git worktree remove`; nothing in the node,
  the CLI or a window does it.
- **The open question on selected folders is answered: offered, never automatic.** A person may have the build output of a selected
  folder (ADR-0052) removed, a folder the node did not make, through the existing `WorkspacesClean` with `build_output_only` (no new
  message), from a node that offers the capability `workspaces.selected.v1` (t-10726):
  - **Which folder.** Only a folder an agent of this node works or worked in as a selected folder (a directory agent in its session
    ledger, not one in a separate worktree the node made), named as that folder or as its Git top; the node removes from the Git top.
    A folder is never chosen only because a window names it, and never one in the node's worktree folder (those are its records').
    Any other path is `workspace.unknown`, as before, every path checked before anything is touched. Without `build_output_only` such a
    path is refused too: a selected folder is never removed, listed by `WorkspacesList` or touched by the node's own pass.
  - **What goes** is decision 4's and Amendment A's rule for a worktree: a real folder at the top that git ignores and that holds
    nothing tracked, `target` beside a `Cargo.toml`, `node_modules` beside a `package.json`, and the owner's
    `workspaces.build_output` names. Nothing is guessed, and a link is never followed. A dry run names the folders and their size first.
  - **Never while in use:** while an agent runs at or below it, or waits to be resumed there, the answer is `kept` with state `in-use`
    and nothing goes; it is asked again right before each removal, and each removal checks the folder is still the one held at its
    path. Each removal is a line in `workspaces.log` (`build-output-removed:<names>`, by `window`).

  Built: the node step 8a38b0a38 (2026-12-18); the window's offer (t-10726, 2026-12-20) in a machine's **Clean up workspaces**:
  **Folders agents work in**, the selected folders the window knows on that machine (each by its Git top, at most 8), each a signed dry
  run of its own, unticked, their build output sent with **Clean build output** only when ticked (docs/ux/main-window.md).
