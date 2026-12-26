# 0157. A person's project list is kept on the hub, the same on each of their devices
Status: Accepted; Amendment B Accepted 2026-12-11 with its schema (the maintainer: "ikisi de evet")
Date: 2026-12-05

Accepted 2026-12-05 by the maintainer, option (a) and the flow of the proposal as designed, through the lead agent-191: "Evet, a".
Built as t-2305 (the hub key), t-2306 (the list, Add and Remove) and t-2307 (the one-click start, the project's menu, the `a` key and
the palette).

Builds on ADR-0113 decision 6 (`UserSettings`: one opaque value per person and key), ADR-0140 (the second key, `agent_names`, and its
merge rule), ADR-0052 (choosing a folder on a machine, `DirectoryInspect`, signed starts) and ADR-0106 (viewers). Origin: the
maintainer's request of 2026-12-05 (t-2298, through the lead agent-191): add and remove projects in the left list, start an agent in a
project with one click, quicker access. The window's side of it is the proposal in [`docs/ux/sidebar-projects.md`](../ux/sidebar-projects.md).

## Context

The window has no project list of its own today. A project shows in the left list (grouped by project) only while an agent of it runs,
and in the Projects screen while a machine reports a folder of it (a node's own `--project` folders as `CheckoutDiscovered`, or a
working folder an agent ran in as `WorkspaceRegistered`). Choosing a folder in the start window (`DirectoryInspect`) leaves nothing
behind: the node keeps no record of it until an agent starts there. So a project with no agent cannot stay in the list, and there is
nothing to remove.

The list the maintainer asks for is the person's own: which projects they keep in view, which are pinned, which they took out. It
says nothing about the projects themselves. Their folders, boards, teams and agents stay as they are, and another person's list may
differ. A list kept only in one browser would differ on the phone and the second browser, which is the case ADR-0140 solved for agent
names with one more `UserSettings` key and no new message.

## Decision

1. **A third key, `projects`.** The hub's closed set of `UserSettings` keys becomes `themes`, `agent_names` and `projects`. No message
   changes shape and no message is added: only the set of keys the hub accepts grows (`crates/agora-hub/src/user_settings.rs` `KEYS`).
   Everything ADR-0113 decision 6 and ADR-0140 decision 1 say of a value holds for it: per person (owner, member or viewer alike),
   opaque to the hub, at most 256 KiB, versioned (`settings.stale`), tagged, one write budget of 60 a minute across the keys, audited
   with the key only.
2. **The value** is the window's own JSON, format 1:
   `{ "agora-projects": 1, "projects": { "<project id>": { "name": "<text>", "folders": [{ "node": "<node id>", "path": "<text>" }],
   "pinned": <bool>, "at": <ms> } } }`.
   - The key is the project id the machine gave when the folder was chosen (`DirectoryInfo.project_id`).
   - `name` is one line of plain text, at most 40 characters, cleaned as an agent name is.
   - `folders` holds at most 8 entries, each path at most 4096 bytes. These are where the person added the project; a start still
     goes through the machine's own check of the folder (ADR-0052).
   - An entry with `"removed": true` is a removal mark. The person took the project out of their list at `at`, so the removal
     reaches their other devices instead of the project coming back from them.
   - At most 500 entries, marks included; the oldest marks go first.
3. **Merging** is by project, and the entry with the later `at` wins (the hub's on a tie), as in ADR-0140 decision 3. A time is believed
   only up to the hub's now plus 5 minutes. A newer format is neither read nor written over. Unknown fields are written back as they
   were, and a value with another person's tag replaces what the browser holds.
4. **What the list does and does not do.** Adding a project chooses a folder on a machine the ordinary way (`DirectoryInspect`, signed
   by a device the machine trusts) and writes the entry; nothing on the machine changes and no agent starts. Removing writes the mark;
   it never deletes files, never stops an agent and never changes a board. An agent that needs you is shown whatever the list says.
   A project an agent runs in that is not on the list still shows, under "Other agents".
   *Clarification of the approved flow (2026-12-05, t-2306):* "not on the list" means a project the person removed (it has a removal
   mark). A project an agent runs in that the person never added or removed is shown as a project row of its own, as the proposal's
   screens show; only a removed project's agents are listed under "Other agents" until they end.
5. **Scope.** Only the person's own windows read the value. The hub does not read it, gives it to no agent, and the terminal client
   keeps its own lists. A viewer (ADR-0106) may keep a list too, of the projects they were given; they get no start button from it.
6. **Older hubs** refuse the key (`protocol.invalid_message`, `field: key`): the window keeps the list in the browser (the same JSON
   under `agora.projects.v1`) and says nothing, as ADR-0140 decision 5 does.

## Consequences

- A project added on the laptop is in the list on the phone after its next read, with no agent running.
- The hub stores folder paths in a person's value. The paths are those the person already sees in their window. They are opaque to
  the hub and shown only to the same person. They are not secrets, but they are personal data that the hub now keeps at rest, like
  agent names. A row in the threat model's data-at-rest table says so.
- No schema shape changes. The `settings.proto` comment and `docs/specs/protocol.md` name the third key, and a golden fixture adds a
  write under it. Per this repository's rules, that comment change needs the maintainer's OK, which is this ADR's decision.
- Per-device choices stay in the browser and never reach the hub: which projects are folded, the kind last started in a project,
  the machine the person last used for it, and what the one-click start does.

## Alternatives considered

- **Browser only.** No hub change, but the list differs on each device, the case ADR-0140 was written to end. Kept as the fallback
  (decision 6).
- **The node keeps the project list** (a signed "add this folder as a project" that persists like a node's `--project`). It would make
  the project a fact of the machine for every person and agent. That is a bigger change (a new command and event, and a node policy
  question) for a list that is one person's view. It is not needed for this request.
- **New hub messages for a project list.** The same as decision 1 with more schema. The opaque per-person value already fits.

## Open questions

1. Should removing a project that the person's agents still run in also offer to close those agents? Recommendation: no. Removing
   stays harmless, and closing an agent stays its own action with its own confirm.

## Amendment A (Accepted, 2026-12-06): a machine says which of its own project folders it could not open

Status of this amendment: **Accepted** (the maintainer, 2026-12-06, to agent-191: "önerileri onaylıyorum").

### Context

Since c330942d4 (agent-191's decision on the t-3228 follow-up), a node no longer stops when one of its own project folders
(`--project`, `node_projects` in `machine.toml`) is not a git checkout it can open. Such a folder may have been moved or deleted, lost
its `.git`, or have no commit yet; since 2026-12-26 also when Git gives no answer within 40 seconds. The node runs without that project and refuses agents in it (`project.not_found`). It says so in
its log, at `agora node run` and in `agora doctor` (`node-project-missing`).

The window does not show it. A machine's own folders reach the window only as `CheckoutDiscovered`, for the folders the node did open
(the Context above), and no message says that one is missing. So the project disappears from the Projects screen and the left list
with no word, and the person may not run `agora doctor`.

### Decision

1. **One field on the node's start.** `NodeOnline` gets `repeated string missing_projects = 12;`, holding the folders the node was told
   are its projects but could not open at this start, as the node was given them, in that order. It holds at most 64 entries, each at
   most 4096 bytes; the hub drops a longer entry and the rest past 64. `NodeOnline` already means "this is the node's present start",
   and a node's projects are fixed for its run, so the list is replaced at each start and at a resync (ADR-0054), and never otherwise.
2. **One field on the machine's snapshot.** `NodeSnapshot` gets `repeated string missing_projects = 28;`, the hub's copy of the field
   from that node's latest `NodeOnline`.
3. **Owner only.** The paths can name the machine's user, as `NodeOnline.binary` can (ADR-0069). The hub sends both fields to the
   owner's windows only. For anyone else it clears them in `redact_startup` (`crates/agora-hub/src/scope.rs`) and in the snapshot,
   with no short form, because a folder name alone would tell a member nothing they can act on.
4. **What the window shows.** On the owner's Projects screen, under that machine, one row per missing folder, with the folder, the
   words "Not available: this folder is not a git checkout with a commit on this machine any more", and what to do: put the folder
   back or make its first commit, then restart Agora on that machine, or remove it from that machine's projects
   (`node_projects` in its `machine.toml`). The row has no start button and is not part of the person's list (decision 2 above): it
   is a fact of the machine, and it goes when the machine's next start no longer reports it. The words are new keys in
   `locales/{en,tr}/web.ftl`. The terminal client is unchanged in this amendment.
5. **No capability.** Both fields are new and empty by default, so an older peer means "none missing" and nothing is negotiated.
   - An older node sends no list. The window shows what it shows today.
   - An older hub drops the field. The window shows what it shows today.
   - An older window ignores the field. It shows what it shows today, and the node's log, its start line and `agora doctor` still
     say it.
   - A newer window cannot tell an older hub or node from one with nothing missing. That is acceptable, because the result is
     today's behaviour.
6. **Fixtures and docs.** One new golden fixture each: a `NodeOnline` with `missing_projects`, and a `NodeSnapshot` with it. No
   published fixture is edited. `docs/specs/protocol.md` names the field where it lists `NodeOnline`. The threat model gets a line that the
   hub keeps these folders at rest and shows them to the owner only, as it does the machine's program path.

### Alternatives considered

- **A new event `CheckoutMissing { node_id, path }`.** It mirrors `CheckoutDiscovered`, but it needs a rule for when a missing folder
  stops being missing (a second event, or a clear on `NodeOnline`). The field on `NodeOnline` gets that rule for free, because the
  start replaces it.
- **The node keeps announcing the folder with `CheckoutDiscovered` and an empty project id.** This changes the meaning of a published
  message, which is not allowed.
- **Nothing in the window; `agora doctor` only.** This is the state since c330942d4. The person who works only in the window is not
  told why a project is gone.

## Amendment B (Accepted, 2026-12-11): the owner forgets a known folder of a machine

Status of this amendment: **Accepted** 2026-12-11 with its schema, option (a), by the maintainer ("ikisi de evet", relayed by
agent-224). Proposed the same day by agent-226 for t-6195, GitHub issue #1269.

### Context

The known folders that Start an agent and Add a project offer are the hub's record of each machine's folders: the checkouts a node
announced (`CheckoutDiscovered`) and its workspaces (`WorkspaceRegistered`). Neither has a removal. The hub's view is rebuilt from the
event store, so a folder that was moved or deleted stays a known folder for good. Since t-6195 (parts 1 and 2) the window no longer
fills one in when its machine cannot open it: it is listed last as **Not found**, and Browse opens the nearest folder above it. It
still cannot be taken out of the list. Remove from list (t-6019, decision 2 above) only changes the person's own list of projects. It
never touches a folder, and a project can keep other folders that still exist.

### Decision

1. **The owner's command.** `CommandRequest` gets `KnownFolderForget known_folder_forget` (the next free number when it is
   reserved, 223 today), with `KnownFolderForget { string node_id = 1; string path = 2; }`: the machine and the folder exactly as the
   machine spelled it in its `CheckoutDiscovered` or `WorkspaceRegistered`. The hub answers it itself; no node is asked. The machine
   may be offline, which is the usual case for a folder that is gone. Only the owner may send it (`auth.forbidden` with
   `action=KnownFolderForget` for anyone else, as for `NodeForget`). A path the hub does not list for that machine is refused with
   `protocol.invalid_message` and `field=path`. It needs no device signature: it changes only the hub's own record, never a machine's
   folders, files or policy.
2. **The hub's event.** `Event` gets `KnownFolderForgotten known_folder_forgotten` (the next free number, 136 today), with
   `KnownFolderForgotten { string node_id = 1; string path = 2; }`. The hub writes it when it takes the command. It is the hub's word
   (producer `hub`): a node's event of this kind is refused at the hub as one only the hub writes (`named_node`, T19), as
   `NodeForgotten` is.
3. **The view.** On `KnownFolderForgotten` the projection drops that machine's checkouts and workspaces whose path is exactly that
   path. Their worktrees go with a checkout; agents, boards, projects, leases and the person's project list are untouched. A snapshot
   leaves them out, and a live window removes them on the event. A later `CheckoutDiscovered` or `WorkspaceRegistered` of the same
   machine and path, after the folder came back, lists it again, so forgetting never hides a folder that exists.
4. **The window.** Each known-folder row in Start an agent (and Add a project) gets a **Forget** item in its ⋯ for the owner, at once
   for a row marked **Not found** and after a question for any other ("It is listed again when its machine reports it."). A member's
   window shows no Forget. The words are new keys in `locales/{en,tr}/web.ftl`.
5. **The CLI.** `agora hub folders [--machine NAME]` lists each machine's known folders from the hub's file, and
   `agora hub folders forget --machine NAME PATH` asks the running hub to forget one, after the owner's yes on that terminal (`--yes`
   for a script). Like `agora hub machines forget`, it goes through the running hub, signed in from its folder, so every window hears
   of it.
6. **No capability.** Both messages are new. An older window never sends the command and ignores the event; an older hub refuses the
   unknown command arm (`protocol.invalid_message`), which the window shows as a failed Forget. Nodes see neither.
7. **Fixtures, docs and tests.** One golden fixture each for the command and the event; no published fixture is edited.
   `docs/specs/protocol.md` names both, and `docs/specs/error-codes.md` the two refusals. Tests: the hub's (forget, then the snapshot
   leaves the folder out, then the folder is announced again and is back; a member is refused; an unknown path is refused; a node
   cannot write the event), the projection's, vitest for the row's Forget, and the CLI's.

### Alternatives considered

- **(b) A hidden-folders list in the person's own `projects` key** (decision 2 above). It needs no schema, but it is one person's
  view only: another device of the same owner that has not synced, the terminal client and the hub's own helpers (route advice, the
  board's folder checks) keep the folder. It also fits neither an `agora hub` command nor a hub test.
- **Forget the folder when its machine reports it missing.** The window learns it only by looking (t-6195), and a folder on a
  removable or network disk is missing for a while and then back. Forgetting is the owner's call.
- **Change `CheckoutDiscovered` to carry a "gone" flag.** That changes the meaning of a published message, which is not allowed.

### Build (Amendment B)

- Schema step (t-6195): `KnownFolderForget` (`CommandRequest` 223), `KnownFolderForgotten` (`Event` 136), fixtures in
  `schema/fixtures/known-folder-forget/` (`tests/known_folder_forget.rs`); the hub refuses a node's `KnownFolderForgotten`
  (`session.rs` `a_node_cannot_say_a_folder_was_forgotten`) and a scoped window never gets it.
- Hub step: `Hub::forget_known_folder` (owner only, routed as `Route::ForgetKnownFolder`), `View::forget_folder` drops the machine's
  checkouts (with their worktrees) and workspaces at exactly that path, and the agents' bindings to those workspaces; a later
  announcement lists the folder again. A folder a running agent works in is refused (`protocol.invalid_message`, `field=path`,
  `reason=in_use`): it evidently exists. Tests: `hub/tests.rs` `the_owner_forgets_a_known_folder_until_its_machine_announces_it_again`
  and `a_folder_a_running_agent_works_in_is_not_forgotten_until_it_stops`.
- CLI step: `agora hub folders [--machine ID]` lists each machine's known folders from the hub's file, and `agora hub folders forget
  --machine ID PATH [--yes]` sends `KnownFolderForget` to the running hub after the owner's yes (`hubcli.rs` `hub_folders`, test
  `known_folders_are_each_machines_checkouts_and_workspaces_once`). The machine is named by its id, as `agora hub machines forget` does.
- Window step: the live window drops the folder on the hub's `KnownFolderForgotten` (`net/view.ts`, `forget-folder.test.ts`); each
  known-folder row of Start an agent and Add a project has an × (**Forget**) for the owner (`KnownFolderForget.tsx`), at once for a
  row marked Not found and after a question for any other (`knownFolders.test.tsx`). A button rather than decision 4's ⋯ item: the
  rows sit in a modal dialog, where a menu list (in a portal outside it) gets no pointer and its Escape closes the dialog.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- The Status line names Amendment B but not Amendment A (Accepted 2026-12-06, missing project folders shown); both are built.
