# 0052. Agents run in the selected directory; separate worktrees are optional
Status: Accepted
Date: 2026-11-11

The maintainer reviewed the selected-directory flow and portable project identity proposal, then instructed implementation
("devam et"). The explicit acceptance came later in the working session: "0052 kabul" (2026-11-11). This accepts the new flow;
existing published request semantics remain unchanged.

Hardening added after review: when the node confines agents (ADR-0047), a launch in a filesystem root, the home folder or a folder that
contains it, a secret folder below it (`.ssh`, `.gnupg`, `.aws`, `.kube`, `.docker`, `.azure`, `.config/gcloud`, `.config/gh`) or the node's
own folder is refused with `directory.protected`. Open items: a confined agent in a user's own checkout can still write `.git/hooks` and
`.git/config` (T8), and the Windows permission entries on a user-owned folder wait for ADR-0050's design.

## Context

The maintainer's intended workflow is to choose a machine, project and working directory, start an agent there, and manage
the resulting sessions from one window. A separate Git worktree for each agent is an optional tool, not the purpose of the product.

The implementation currently enforces the opposite: `Supervisor::start` always creates a worktree, the web start form offers
only registered projects and agent kinds, and the CLI has no working-directory option. Published `AgentStart` also defines an
empty `worktree_id` as a request to create a worktree. Changing a label in the UI cannot provide the requested behavior.

This decision replaces the default-isolation choice in ADR-0003 for the new launch flow. It does not reinterpret existing messages.
Tracking issue: #235.

## Decision

1. **Launch in a directory the user chooses.** The primary flow is machine → project/folder → agent → start. An existing project
   offers its current checkout as the initial directory; the user may choose another directory or a subdirectory. Launch uses
   the exact selected directory as the process cwd. No branch, clone or worktree is created in this mode. Git is not required
   to open an agent in a folder. The initial implementation concerns new sessions managed by the node, not adopting unrelated
   processes that were already running in another terminal.
2. **A separate worktree is an explicit option.** The launch form defaults to the selected existing directory. A secondary
   "Separate worktree" option creates a branch/worktree when the selected folder belongs to a Git checkout. A non-Git folder
   does not offer that option. CLI commands expose the same choice with `--cwd` and an explicit worktree option; new CLI
   behavior uses a new command path rather than changing the meaning of the published legacy request.
3. **Folders are available without restarting the node.** The node can inspect/register an existing directory selected by the
   owner and return a stable node-local workspace reference, its canonical directory, and its Git project/checkout identity
   when available. The web client can select a known project or enter a directory on the selected machine. Selection is not
   limited to the projects passed to `node run` at startup. A folder outside a Git checkout is a workspace with no Git project
   identity; it is not assigned a fabricated repository identity.
4. **Workspace ownership is explicit.** Runtime and state distinguish an existing user-owned directory from a node-created
   worktree, and keep the launch cwd separate from a Git checkout root. Stopping an agent, abandoning a failed start, removing
   a session, or uninstalling the node must never remove an existing directory, reset it, clean it or delete its branch.
   Worktree cleanup applies only to worktrees the node created. Restart/resume preserves the selected cwd and launch mode.
5. **Sharing is permitted and attribution is honest.** Several agents may use the same existing folder. The UI indicates that
   they share files and shows repository changes as changes to that workspace, without attributing the same diff independently
   to each agent. Existing edits and untracked files are preserved. File leases continue to govern writes mediated by the node;
   as today, leases cannot prevent a CLI agent's own shell from editing a shared file. A non-Git workspace has terminals and agent
   state, but no Git history or Git diff view.
6. **Authority remains on the node.** Directory inspection, registration and launch respect node-local policy and device/project
   limits. A trusted owner's authorization binds the selected node, canonical directory and launch mode; a hub cannot substitute
   a different directory under a generic start grant. Paths are resolved on the selected machine, revalidated at launch, and
   checked after symlink resolution. A team member cannot register arbitrary machine paths or use another project's directory
   through this flow. Directory browsing is limited to paths the node allows that device to inspect. An explicit owner-signed
   request may select an allowed path without preconfiguring every project through a daemon restart.
7. **Extend the protocol instead of repurposing it.** Keep published `AgentStart`, `worktree_id`, worktree events and golden
   fixtures unchanged. Add a capability and new messages for directory inspection/registration, explicit directory/worktree
   launch, and workspace ownership/state. Emit a workspace binding before the agent that uses it. Old clients retain their
   existing behavior; new clients show capability availability and never silently create a worktree when directory launch is
   unavailable. The implementation PR must enumerate the new messages and signature binding before schema generation.
8. **Keep agent integrations declarative.** Apply the selected cwd to L1 terminal agents and to the hosted session of L2/L3
   agents through their existing manifest/adapter interfaces. Mesh endpoints and generated integration files remain scoped to
   an agent. Starting a second agent in the same directory must not overwrite the first agent's integration configuration or
   overwrite existing user configuration. No agent-specific logic belongs in core crates.

### Optional portable project identity

The maintainer also suggested storing a project identifier in repositories to associate the same project across machines.
Use the neutral field name `project_id`, independent of the final product name. It identifies the logical project, not a
machine, folder, branch or agent session.

- Offer a one-time, random project ID in dedicated project metadata when the owner explicitly chooses to create it. A Git
  repository can commit that metadata so ordinary clones carry the same ID. Do not create or commit it automatically on launch.
  The metadata file is `.agent-project.json`, containing a UUID `project_id` at the Git root or selected non-Git folder.
- Keep the current normalized remote/root-commit discovery as the zero-configuration fallback when no explicit ID exists.
  Keep detected Git identity separate from the optional logical project ID; do not rewrite published IDs in place. Existing
  bindings need explicit association/migration through the additive protocol, with the owner's confirmation.
- The hub groups an owner's confirmed checkouts under the same logical project. Each retains its node, canonical path,
  branch, commit, local edits and sessions. The same ID does not imply identical file contents; Git or another explicit
  synchronization mechanism transfers changes between machines.
- An independent project or fork can remove its copied metadata and explicitly run `project init` for a new ID. A changed ID or a conflict with an existing
  binding must not silently merge or split projects. A repository-supplied ID is untrusted metadata, never authorization to
  access another owner's project, join its mesh or widen a device's project limits.
- Non-Git folders may be explicitly associated with a logical project by the owner while retaining their lack of Git history
  and per-agent Git attribution. A standalone folder need not create project metadata at all.

For example, one logical project can contain an Ubuntu checkout at `/srv/shop`, a macOS checkout at
`/Users/owner/code/shop`, and a Windows checkout at `D:\\code\\shop`, all with different agent sessions and independently
selected working directories. A worktree is not required for any of them.

## Acceptance criteria

- A fake terminal agent reports the exact selected cwd, including a nested folder and a folder whose path contains spaces.
- A fake adapter session receives the selected directory; its resume preserves it.
- Directory mode leaves the Git branch and worktree list unchanged, preserves existing edits, and works outside Git.
- Two agents can run in the same directory with distinct sessions and mesh endpoints; the UI marks their shared workspace.
- Stopping either agent and a failed launch leave the existing folder, branch and user configuration intact.
- Separate-worktree mode still creates an isolated worktree only when selected and never substitutes itself for directory mode.
- A new directory is selectable while the node remains running. Invalid, inaccessible, out-of-policy and substituted paths are
  refused on the node. A member cannot escape the projects granted to that member.
- With confinement enabled and no parent-checkout write allowance, an agent can write in its selected subdirectory
  but cannot write in the parent checkout; test outside the shared writable temp folder in both launch modes.
- Published protocol fixtures remain unchanged. Old/new-client capability behavior is covered by integration tests.
- Portable project IDs, when chosen, group confirmed clones across nodes without merging their paths or sessions. Repositories
  without metadata retain automatic discovery; copied IDs and changed metadata cannot bypass owner/project authorization.
- The web flow is verified in both themes, with English/Turkish strings in Fluent. Platform CI checks cwd on all three systems.

## Consequences and rollout

The primary product is a session control plane over user-selected projects and folders. Git worktrees remain available for
users who want isolation. Shared-directory changes cannot have reliable per-agent attribution, and the UI must say so.

Implementation updates `vision.md`, `architecture.md`, the glossary, launch UX and backlog in the implementing PRs. Issue #235 owns the integrated protocol/domain, node supervision, CLI and web changes. The schema and runtime behavior
are extended additively; the wire fields and signature format are documented in `docs/specs/protocol.md`. No existing agent or working directory is migrated automatically.

## Alternatives considered

- Keep creating worktrees and only expose their parent directory: this does not launch in the user's selected working copy.
- Reinterpret an empty `AgentStart.worktree_id`: this breaks the published request's meaning.
- Automatically attach arbitrary existing terminal processes: a separate feature with process/PTY ownership requirements.

## Amendment A: one project id per folder (2026-12-03)

Status: **Accepted, option A** (the maintainer, 2026-12-03). The maintainer first approved B with K1 ("K1-K23 arsındaki her şeyi tek tek
onaylıyorum"). Building it showed that every Agora agent on all four machines, and the whole shared board, are under the file's id
(`id:b7cd6c7e…`), so B with the file removed would have moved them all and emptied the board until migrated. Asked again, the maintainer
chose A ("A'ya geç"): the file's id wins everywhere, a node's own registered project included, and Agora's file stays.

**What happens today** (t-940, found in agent-86's guide run, t-931). Two paths name a project differently:
- A node's own projects (the folder `agora` was typed in, `node run --project`) are registered by their checkout id
  (`github.com/<owner>/<repo>#<root commit>`, `daemon/node.rs`). `.agent-project.json` is never read there.
- A folder chosen in the window (`directory.inspect`) takes the portable id from that file first.

So a repository that carries the file is two projects on one machine when it is also a node's own project. Agora's own repository
does: its file came in with #1027 (2026-11-23), not by a deliberate choice. Effects:
- `agora hub user projects` lists the folder twice.
- ADR-0049 Amendment A gives the folder to neither project, so a member granted either one cannot start an agent there.
- Grants, the board and history are split between the two ids.

What is already fixed without a decision: `agora hub user projects`, `hub user list` and the "More than one project fits" choice
name such a folder by each project's id, and that id grants.

**Options.**
- **A. The file wins everywhere.** Registration reads `.agent-project.json` as `directory.inspect` does. Cross-machine grouping works
  for registered projects. But the registered project's id changes: grants, board tasks and history recorded under the checkout id
  need an owner-confirmed migration (this ADR: "existing bindings need explicit association/migration"), and a repository-supplied id
  becomes what grants are keyed on.
- **B. A registered project keeps its id.** Inside a registered project's root, `directory.inspect` answers the registered checkout id.
  The portable id applies only to folders that are not a node's own project. No published id is rewritten ("do not rewrite published
  IDs in place"). A folder bound to the portable id before shows "identity changed" once and the owner confirms. Cost: a registered
  project is not grouped across machines by its file.
- **C. Both ids stay; the node lets either grant work.** `known_project` treats a folder reported for two ids by the same node as
  belonging to both. Nothing is migrated, but the split of board and history stays.

**Also to decide:** whether Agora's own `.agent-project.json` is removed. It was not chosen on purpose. Removing it moves directory
launches in Agora clones from `id:b7cd6c7e…` back to the checkout id, with one "identity changed" confirmation per machine.

**Recommendation:** B, and remove Agora's file. B is the smallest change, rewrites no published id and keeps grants keyed on what the
node itself discovered. A can follow later as an explicit, owner-confirmed "group this project across machines" step.

**As built (option A, t-940).** The node reads a checkout's `.agent-project.json` at the root of the checkout a start is made from
(`directory::checkout_project`): the owner's own project, or, for a helper an agent asks for, the folder that agent names, which may be
its own worktree, where it can write the file. That is the id `directory.inspect` already gave that folder before this change; the start
is signed over what inspect showed, and the check that a helper is never confined less than its asker (`below_asker`) keeps a copied id
from lowering confinement. In detail:
- a node's own project (`agora` in a folder, `node run --project`) is registered, and reported to the hub, under the file's id;
- a start in a separate worktree takes it from the checkout it is made from, and the worktree's recorded project is that id;
- a run recorded before, under the checkout's own id, keeps it: resume and restore take the recorded id, and the comparison accepts
  either id of the folder (the file in an agent's worktree can only name the project the run already has).

The upgrade, for a repository that carries the file and is a node's own project: at the node's next start the project's id becomes the
file's, the node logs the change once (`project <root>: the id of its .agent-project.json, … in place of its checkout id …`), and the
hub replaces the checkout's entry (it is keyed by the checkout's path), so `agora hub user projects` lists the folder once. Grants or
board tasks stored under the checkout's id stay under it (none existed on blackview: every Agora run there was already under the
file's id). Ticking "Create a shared project identity" in a node's own project while the node runs takes effect at its next start.


## Status of the build (2026-12-13, t-6777)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- The Windows permission entries that "wait for ADR-0050's design": ADR-0050's confinement is built and switched off (`ENABLED = false` in `crates/agora-platform/src/winconfine.rs`; `AGORA_WINDOWS_CONFINEMENT` turns it on for a check).
- An agent's folder deleted and made again under the same path as another project is not shown as the agent's, and nothing is started or
  written there for it (t-13863, `crates/agora-node/src/folder_place.rs`). The node keeps the folder's volume, file number and time of
  making. While they stay, nothing is asked and a project that changes in place keeps its agent, as before. Other numbers only make the node
  ask whose project is there, by the rules a resume goes by; a yes is kept, a no or no answer is asked again a few seconds later. Files,
  Changes and the history then answer `agent.folder_changed` (`node.timeout` while Git gives no answer), the counts are taken back, a crashed
  agent is not started again there, its jobs, its flow's checks and the look for a handed-over commit are refused, and the files a kept agent
  is owed are not written. The running agent itself is not ended.
