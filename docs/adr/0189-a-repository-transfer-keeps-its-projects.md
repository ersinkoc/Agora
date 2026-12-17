# 0189. A repository transfer keeps its projects
Status: Accepted
Date: 2026-12-17
Task: t-10319 (rename plan, finding 1)

Accepted on 2026-12-18 in the [maintainer's answer to the leader's list](../backlog/decisions.md#2026-12-18--repository-identity-linux-release-size-and-three-live-checks),
as relayed by agent-224. Implementing this decision is a prerequisite for moving the repository from `ersinkoc/Agora`
to `agorawing/agora` under [ADR-0188](0188-agora-wing-the-product-name-and-the-wing.md).

## Context

A project without `.agent-project.json` has the id `normalized origin + root commit` (ADR-0003, ADR-0052,
`crates/agora-core/src/project.rs`). [ADR-0115](0115-a-repository-on-a-case-insensitive-host-is-one-project-whatever-the-case-of-its-url.md)
folds the **case** of a GitHub, GitLab, Bitbucket or Codeberg path, so `…/ersinkoc/Agora` and `…/ersinkoc/agora` are one project.
A **transfer** to another owner is not a case change: a clone made before the transfer keeps `github.com/ersinkoc/agora`, a
clone made after has `github.com/agorawing/agora`, and the same root commit gives two ids. The window shows one repository as
two projects, and the hub never sees the project as shared (the failure ADR-0115 closed for case). GitHub keeps answering at the old
URL, so both kinds of clone work side by side. Any repository a person transfers or renames hits the same thing.

## Decision

1. **A known-moves table in `agora-core`, beside the host list of ADR-0115.** It maps a normalized `host/owner/repo` to the one it
   moved to, and `normalize_remote` applies it after the case fold, so both clones normalize to the same id. The first entry is
   `github.com/ersinkoc/agora` → `github.com/agorawing/agora`. The table is data; adding a move is a one-line change with a test. It
   is compiled in (not configurable per node), because two nodes with different tables would split a project again.
2. **Which id wins.** The **new** location's id (`github.com/agorawing/agora#<root>`). Old clones are folded to it by the node when
   it computes the id and by the hub when it reads events and `BoardCall`s from older nodes, exactly as ADR-0115 decisions 2–4:
   stored events are not rewritten; the fold happens on read; a downgrade still reads its store; a confirmed binding that differs only
   by the table is the same project (no "identity changed" prompt; the binding file is rewritten at the next confirmed start); a running
   agent keeps the id it reported until it exits.
3. **A portable id is the other way and stays available.** A repository that carries `.agent-project.json` is unaffected by any of this.
   This record does not add one to this repository (that would change the id of its registered projects too).
4. **When the table is built.** Before the transfer: the table, the hub fold and their golden tests ship in a release that every machine
   runs (the transfer waits for it, [ADR-0188](0188-agora-wing-the-product-name-and-the-wing.md) decision 7). A node older than that release
   keeps sending the old id; the hub folds it, so mixed fleets meet in one project.
5. **Tests (plan).** Golden ids: the old URL, the new URL, mixed case, `.git` suffix, `ssh://` and `git@` forms of both fold to
   one id with the same root commit; an unrelated repository of the new owner is not folded; the hub merges events of an old and a new node
   into one project; a binding made under the old id is accepted under the new one without a prompt; a store written before the change
   reads back unchanged. The existing ADR-0115 tests stay as they are.
6. **Docs.** `architecture.md` (project identity), `protocol.md` (the id text), the comment on `normalize_remote`, the glossary's Project row,
   `CHANGELOG`.

## Consequences

- Clones of this repository before and after the transfer are one project, and so is any later move added to the table.
- Project ids of this repository print as `github.com/agorawing/agora#…` once the change is built; where a client takes a display name from the id it
  shows `agora`.
- The fold is a change to a published value's text; old and new nodes agree because the hub folds (as ADR-0115).
- Existing clones can keep their old remote URL during the transition. Changing each clone's remote by hand would split
  the project until the last clone changed.
