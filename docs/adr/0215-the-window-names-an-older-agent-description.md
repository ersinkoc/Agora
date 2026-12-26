# 0215. The window names an older agent description and sets it aside
Status: Proposed
Date: 2026-12-26
Task: t-15526

What is left of t-15503 (`461c7a831`). Written from the code on `cb2ce4f4c`; nothing here is built.

## Context

Agora knows each coding tool by a description (a manifest). Every program carries the current ones; a file in the machine's manifests folder
replaces the built-in one of its kind. An **unchanged** copy of an older shipped file is passed over by itself. A **changed** one stays in
force, because a person may have wanted it. When it is older than the built-in one, that machine misses what the newer description
brings: agents of the kind may not come back after a restart, or their state is read wrongly.

Only `agora update`, `agora doctor` and the machine's log say so today, with `agora manifests set-aside KIND`. Somebody who only uses the
window never learns it.

## Decision (recommended)

### What the person sees and presses

In **Settings → Agents**, at that kind on that machine: "This machine uses an older description of Codex (2026.11.1; this Agora has
2026.12.3). If you did not change it on purpose, use the built-in one." and one button, **Use the built-in one**, for the owner.

It renames the file, as the command does: nothing is deleted and no other file is written over. The answer names the old and the new file
name, so that a person can put it back. Running agents go on as they are; the next start of the kind uses the built-in description, with
no restart of Agora (the folder is read before each start).

No notice, no badge and no question at the start: the machine works, and the file may be there on purpose. A file as new as the built-in
one, or newer, is not mentioned.

### Schema

The window already asks each machine for its kinds when it opens this page. The word goes there, so there is **no field in `NodeSnapshot`**
and no event; 42 stays ADR-0019 Amendment F's.

- `AgentKind.older_description` (19): `OlderDescription { version, built_in_version, sha256 }`, absent when there is none. No file name and no
  path: whoever may see the machine's kinds gets this answer.
- `CommandRequest`: `AgentDescriptionSetAside { kind, sha256, authorization }`; `CommandOk`: `AgentDescriptionSetAsideDone { file, aside }`,
  names only.
- Capability `agent.description_set_aside.v1`.

The tags in `CommandRequest` and `CommandOk` are given out when the step starts.

### What the node checks

The command is **signed** by the owner's device, under a text of its own over the machine, the kind and the file's hash (ADR-0020). It changes
which command line starts an agent, and a person may have added a guard to it, so a hub must not be able to do it alone.

The node looks again and refuses unless the kind's file still has that hash and is still older than the built-in one. It chooses the file
itself; no path ever comes from outside. An agent gets no tool for it.

### Order

1. Schema, node and hub, with the rename that `agora manifests set-aside` has today moved to where both use it; a threat-model row.
2. The window's sentence and button, in both languages. They need room in the bundle, so this waits for t-15599.

## Alternatives

- **Say it in the window, without the button**: the sentence and the command to copy. No signed command, only field 19. Smaller, and enough
  if this is as rare as it seems; how many machines have such a file is not known.
- **Set changed files aside by itself.** Rejected with t-15503: it would undo a person's choice.
- **Leave it as it is.** `agora update` in a terminal and `agora doctor` say it; an update from the window does not.

## Question for the maintainer

When a machine still uses an older description of a coding tool that somebody once changed, may the window say so and offer one button to
go back to the built-in one? We recommend yes. It adds one field, one signed request and one answer to the schema.
