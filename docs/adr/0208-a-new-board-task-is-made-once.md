# 0208. A new board task is made once, however often its request is sent
Status: Proposed
Date: 2026-12-23

Proposed by agent-313 for card t-13522 (audit of the window's text boxes; agent-305 asked for it). Nothing of it is built before the
maintainer's yes.

## Context

A person adds a task in the task editor (`BoardTaskCreate`, `schema/agora/v1/commands.proto`). When the answer is lost (the link drops,
the window times out) the editor says the save failed, though the hub or the machine may already have made the card. The person presses
**Add task** again, and the board has the same task twice. Nothing tells the second request from a new task.

Every command already travels in a `CommandRequest` with an `idempotency_key`, whose comment says "A retried request with the same key must
not repeat its effect". The window sends one for an agent's prompt (F518530), a Team chat post (t-3741) and a broadcast (ADR-0192), and
those handlers keep it (for a post, `crates/agora-hub/src/hub/team_chat.rs`: the key beside the message id, 24 hours, 128 bytes at most). A
board's create gets none and keeps none, on the hub's board and on a machine's own board alike.

## Decision

1. **The window sends a key with every new task.** The task editor makes one key when it opens and keeps it while the draft is unchanged
   (as Team chat does); a changed draft gets a new key. It goes in the existing `CommandRequest.idempotency_key`: no new field.
2. **The board that makes the task keeps the key.** The hub's board (and a machine's own board, through the node) stores the key, the
   person and the new task's id in the same transaction as the card, for 24 hours, at most 128 bytes. A request with a key it holds, from
   the same person and the same project, answers the first task's id and makes nothing. Another person's or project's request with that
   key is a new task (the key is scoped, never a way to read someone else's card).
3. **Old windows and boards are unchanged.** A window that sends no key makes a task each time, as now. A board that does not keep keys
   makes a task each time too; no capability is needed, since nothing is refused and nothing new is said.
4. **Only creation.** Edits, moves, finishes and archives already name the task and its revision; a repeat of them changes nothing new.

## Consequences

- A retried **Add task** after a lost answer gives the person the card they already made.
- A draft the person changes after a lost answer is a new task (a new key), so there two cards can still exist; the board shows both.
- The hub's store holds one small row per new task for a day.
- Docs: `docs/specs/protocol.md` (the idempotency key's reach), `docs/ux/task-board.md` (Add task after a lost answer).

## Alternatives

- A `request_key` field in `BoardTaskCreate`: the same effect, but a schema change, while the envelope already carries the key.
- The window asks the board whether a task with the same title was made a moment ago: a guess that merges two real tasks of one title.
