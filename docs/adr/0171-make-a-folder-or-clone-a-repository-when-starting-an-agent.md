# 0171. Make a folder or clone a repository when starting an agent

Status: Accepted 2026-12-10, with its schema (the maintainer's explicit answer to agent-224 in chat, 2026-12-10: "evet")
Date: 2026-12-10

Accepted with the schema of decision 4; the open questions' proposed answers stand (`owner/repo` is GitHub over https; 30 minutes).

Proposed by blackview/agent-224 (project leader) from the maintainer's request in chat, 2026-12-10: "in the Start an agent dialog, let me
make a new folder wherever I want, or git clone into a folder, so I can start working from a GitHub repository by cloning it."

Builds on [ADR-0141](0141-project-github-tracking-and-approved-actions.md) (a project's GitHub; the node's own GitHub sign-in) and the Start an agent
dialog (`apps/web/src/components/StartAgent.tsx`). Secrets stay on the node: a clone uses the machine's own git credentials (credential
helper, SSH agent, the node's GitHub sign-in); the window and the hub never see them.

## Context

The Start an agent dialog browses folders that already exist on the chosen machine. To work on something new the person has to open a
terminal on that machine, make the folder or clone the repository, and come back. Nothing in the protocol makes a folder or clones.

## Decision

1. **New folder.** The dialog's folder browser gets "New folder…". The person types a name; the node makes that one folder inside the
   folder being browsed, and the browser opens it. The name is one path part: not empty, at most 255 bytes, no separator, not `.` or
   `..`, and nothing the machine's file system refuses (checked in `agora-platform`). An existing name is refused, never reused. The
   parent must be a folder the person may start agents in on that machine (the same check as starting there).

2. **Clone a repository.** The dialog gets a second way in, "Clone a repository", next to choosing a folder. The person gives:
   - the address: `https://…`, `ssh://…`, `git@host:owner/repo`, or the short `owner/repo` for GitHub;
   - where: a parent folder on the machine (browsed as today) and a folder name (default: the repository's name);
   - optionally a branch.
   The node runs `git clone` itself, with:
   - only the `https`, `ssh` and scp-like forms (no `file://`, `ext::`, local paths, or an address starting with `-`), and
     `-c protocol.file.allow=never -c protocol.ext.allow=never`;
   - `GIT_TERMINAL_PROMPT=0` and no stdin, so a missing credential fails instead of waiting;
   - no submodules unless the person ticks "with submodules";
   - a time limit (30 minutes) and a cancel;
   - a target that must not exist yet, or be an empty folder.
   Progress lines (redacted, bounded) stream to the window that asked. When the clone ends, the dialog goes on with the new folder
   selected, as if the person had browsed to it, and the kinds, sessions and Start work as today.

3. **Credentials stay on the machine.** The clone uses that machine's own git setup. A private repository works when that machine can
   already fetch it (its credential helper, SSH key, or the node's GitHub sign-in). Otherwise the clone fails with
   `git.clone_auth` and the window says to sign that machine in to the host. The address is shown and audited without any user:password
   part, and an address carrying one is refused (`git.clone_address`).

4. **Schema** (append-only; needs the maintainer's explicit OK):
   - `CommandRequest`: `FolderCreate { node_id, parent, name }`, `RepoClone { node_id, address, parent, name, branch, submodules }`,
     `RepoCloneCancel { clone_id }`;
   - an event `RepoCloneProgress { clone_id, line }` and `RepoCloneFinished { clone_id, path, error_code }` to the asking window;
   - capabilities `files.folder_create.v1` and `git.clone.v1` (the dialog shows each choice only when the machine offers it);
   - error codes `files.folder_exists`, `files.folder_name`, `git.clone_address`, `git.clone_auth`, `git.clone_failed`,
     `git.clone_target`.

5. **Who may.** The same people who may start an agent on that machine in that place. Node policy can turn either off
   (`files.folder_create = off`, `git.clone = off`); both are on by default.

### Step 1 clarifications (t-5890, agent-224's review, 2026-12-10)

These narrow decision 4 and change nothing the maintainer accepted:

- **Signed over the hub.** `FolderCreate` and `RepoClone` carry a `DirectoryAuthorization` signed by a trusted device over their own
  bytes (`folder-create-v1`: node, parent, name; `repo-clone-v1`: node, address, parent, name, branch, submodules; then nonce and
  expiry), so a hub cannot make a folder or clone an address the person did not choose (the hub cannot widen node policy). The node's
  own control socket needs none. `RepoCloneCancel` is unsigned: it can only stop work.
- **No `node_id` in the bodies.** `CommandRequest.target_node` names the machine, as for `DirectoryList`, and the signed bytes bind it.
- **Progress is not an event.** `RepoCloneProgress` is a memory-only frame on the events stream (kind 9, like ADR-0166's output lines),
  to the asking session only, at most two a second and 200 bytes a line. `RepoCloneFinished` is the event (131) and the audit.
- **Numbers.** `CommandRequest` 209 `FolderCreate`, 210 `RepoClone`, 211 `RepoCloneCancel`; `CommandOk` 98 `FolderCreateResult`,
  99 `RepoCloneStarted`; `Event` 131 `RepoCloneFinished`; threat model T133. The error codes take a stable `reason` or `detail` word
  (`docs/specs/error-codes.md`), `userinfo` for an address with a user:password part.
- **Who, in step 1.** The hub relays the three commands only from the unscoped owner until the node step places folders for the people
  who may start agents there (fails closed).

### Build note: members (t-5890 step 3, 2026-12-11)

Decision 5 as built (agent-224's review): the hub relays a new folder or a clone from a member, or an owner's device limited to
projects, only for a parent in a folder of their projects on that machine, judged as a folder listing is, and their stop only for a
clone that window session asked for; never from a viewer. A clone's outcome (`RepoCloneFinished`) reaches whoever holds the project its
folder is in. The node takes a routed parent only when it is spelled as its real path (as a start's folder), so the place the hub judged
is the place it opens, and judges a device it limits to projects again by the real path of the folder it has open.
`docs/specs/protocol.md` has the details.

t-6137 (2026-12-11, agent-224's review): the stop and the progress lines are the asking person's, not only the asking window's. The
hub keeps who asked for a clone for its life, so the same person stops it, and follows it, from any of their windows, also after a
reload; another member is still refused, and the owner's stop of another person's clone names that person in the audit.

### Build note: staged clones (t-6112, 2026-12-11)

git no longer writes by a path inside the project (agent-224's choice A): it clones into the node's own private staging below its data
folder, and after a clean exit the node moves what it cloned into the target folder it holds open, through the handles, never
replacing anything; on another volume it is copied in through the handles (step 2), and a failure takes back what was put there.

## Consequences

- A person can go from a repository address to a running agent in one dialog, on any of their machines.
- The node runs one more outside program (git) with network access, bounded by the scheme list, no prompt, the time limit and the cancel.
  A threat-model row covers a hostile address and a huge repository (the time limit and the cancel; disk is the owner's).
- A clone into a project's folder does not add a project; starting an agent there does, as today.

## Steps

1. Schema, error codes, capabilities, threat-model row.
2. Node: `FolderCreate`; `RepoClone` with the checks above, progress, cancel, audit; fake git for tests.
3. Window: "New folder…" in the browser; "Clone a repository" with its fields, progress and errors; both themes; en/tr.
4. End to end: a clone from a local bare repository served over a test https/ssh stand-in, a refused address, a cancel.

## Open questions

1. GitHub short form `owner/repo` expands to `https://github.com/owner/repo.git`? (Proposed: yes.)
2. Time limit 30 minutes? (Proposed: yes.)
