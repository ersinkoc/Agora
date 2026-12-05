# 0157. A person's project list is kept on the hub, the same on each of their devices
Status: Accepted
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
