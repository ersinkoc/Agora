# Evidence audit: the hub's machine-board forwards (t-6485, 2026-12-12)

Auditor: agent-235 (blackview). Lead: agent-224. The card was agent-227's (t-6489), who handed over a lead (F2700) with a proof
draft. The auditor wrote none of the audited code.

**Scope:** the hub routing a person's action to a machine's own board:
- t-6186: BoardEdit stage, reopen, add and place (8323f058f and before);
- t-6360: Finish (Mark done and Send to review), store `VERSION_6` (5f199a792);
- t-6381: `TaskRead` forwarded, `confine_answer` (4a13a7b3b);
- t-6432: the window's finish (103e5aa83);
- t-6454: rows set aside (2e124f430), only where it meets the above.

**Method:**
- A fresh read-only reviewer hunted first, without the auditor's conclusions.
- Each proof ran twice on 96cad3d63, with a control first.
- Each regression test was seen failing on a red tree (96cad3d63 plus the tests, own target), then passed 3/3 with the fix.

One proof (F2703) left the machine-board path: the same root cause was worse on the hub's own board.

## F2703 (High): reopening an accepted task made a project's shared board unavailable after the next hub restart

- **Contract:** protocol.md, Reopen: "Its report, summary and history stay". The hub board's load (`board/mod.rs`): a damaged snapshot is
  ignored, and the board is then `board.unavailable`.
- **Root cause:** a Reopen leaves an open task with an Accepted report. The load required Accepted to mean done, and any row it refused
  refused the whole snapshot (`Vec::new()`). Mark done of a returned task likewise left a done task with a Returned report, which
  required not done.
- **Reach:** any owner on any Review board, with the ordinary Reopen of a task accepted after Send to review, or of an agent's
  accepted report.
- **Proof** (an extension of `a_person_marks_a_task_done_or_sends_one_to_review_and_both_outlive_a_restart`):
  - control: a restart after a marked-done task was reopened; the board read back whole, and both tasks read OK.
  - case: the accepted task reopened, then a restart; `task_read` of every task in the project gave `board_unavailable`, while the
    projection still listed them.
- **What was kept:** a board that fails to load refuses writes (`stream.rs`), so the stored snapshot stays as it was. A hub with the fix
  reads it again: nothing to migrate.
- **Fix:** the load accepts a decided report on a task the person moved on. Accepted means done with its reporter, or open or claimed
  after a Reopen. Returned is valid done or not.
- **Test:** `every_edit_of_a_review_board_is_read_back_after_a_hub_restart` (hub/tests.rs) runs every person edit and both decisions,
  with a restart and a read of every task after each step. Red at "an accepted task reopened".

## F2704 (Low-Medium, fails closed): after a hub restart, Send to review was refused until an agent touched the board

- **Root cause:** the restored board's broker turned Review on only inside an agent's board call (`board_call`). `edit_board` did
  not, so the person's `Edit::Finish` Review found Review off: `protocol.invalid_message` `finish.target`.
- **Found by:** the F2703 regression test, red at the first Send to review after a restart.
- **Fix:** `Boards::edit_board` makes the same check of the view.

## F2700 (Medium): a review the owner sent and then returned was set aside at the machine's next start

- **Credit:** agent-227's lead (t-6489), also found by the reviewer.
- **Root cause:** a person's Send to review writes a report naming no agent (`reported_by_user_id` "owner"). After a Return, the row is
  open with a Returned report that names no agent. `Row::into_entry` required an agent for Returned. `local_review_decide` wrote it
  through plain `mutate`, which does not read back what it writes.
- **Effect:**
  - the next node start set the card aside ("entry"), and every card linking to it with it;
  - once an agent claimed the card, the hub's `valid_row` dropped the node's updates for it.
- **Proof:**
  - control: the same card accepted instead was read back Done;
  - case: return answered Ok, the card was Open before the restart, and after it the card was gone and listed in
    `local-task-boards.rows-aside.json`.
- **Fix:**
  - the row check takes a report by the person as well as by an agent, with any holder once it is decided;
  - `valid_row` takes a claimed card with a person's report once that report is decided (a pending one stays refused);
  - `local_review_decide` goes through `mutate_readable`.

## F2702 (Medium, fails closed): on a machine's Review board, a reviewed card could not be reopened or marked done

- **Root cause:** the same row check. `mutate_readable` refused the edit (`protocol.invalid_message` `field=edit`) because the card it
  would write could not be read back.
- **Effect:** on a Review board, nearly every done card was accepted and could not be reopened; a card whose report was returned
  could not be marked done.
- **Proof:**
  - control: a card marked done without a review was reopened and marked done again;
  - case: Reopen of an accepted card was `Err(ProtocolInvalidMessage)`, and so was Mark done of a card whose agent's report was
    returned.
- **Fix:** the row check change of F2700 and F2703.
- **Test:** `every_edit_of_a_review_board_is_read_back_after_a_restart` (own_board_edit_tests.rs) runs the owner's edits, both
  decisions, an agent's claim and report between them, and a restart after each step, with nothing set aside. Red at the reopen of the
  accepted card.

## F2701 (design, recorded): Mark done on a machine's Review board needs no person's signature on the node

- **What was found:** Accept on a machine's board carries an owner-device signature the node verifies (`local_review_decision`).
  `BoardTaskFinish` has no field for one, so a hub that is compromised can move a claimed card to Done on a Review board.
  ADR-0163 Amendment A calls Mark done "Take back and Accept in one recorded step".
- **Shown by:** reading, and the existing `board_edit_finish_withdraws_held_prompt_and_notifies_holder`, which finishes a claimed card
  with no authorization.
- **Decided by the lead:**
  - recorded as a residual in `docs/security/threat-model.md`;
  - the signed form proposed as ADR-0163 Amendment B, which the maintainer accepted the same day (6721880e1); not built yet.

## Lows

- **Fixed:** protocol.md said a node takes no `finish`.
- **Recorded in `docs/backlog/follow-ups.md`:**
  - one damaged review below version 6 sets a machine's whole store aside;
  - a `TaskRead` answer is not checked again against a grant revoked while the read was in flight.

## Found sound

- **Scope:**
  - `BoardEdit`, Finish included, is the unscoped owner's only (`dispatch.rs`).
  - `TaskRead` needs the owner, or a member's or viewer's grant for that machine and project.
  - The target node comes from one field, `target_node`, in every check.
- **Capability:** `board.stage.v1`, `board.finish.v1` and `task.read.local.v1` are checked per command before forwarding. A node
  offers them only while it writes its own board.
- **Finish:**
  - the claim revision is compared under the board lock and fails closed;
  - release and finish are one staged change;
  - Finish from Review is stale.
- **The "owner" marker:** only a person's edit writes it. No agent or mesh tool can set it, and the window shows a word for it, not the
  id.
- **Answers:**
  - each answer returns on its own request's channel, with a deadline and the in-flight cap;
  - the detail is capped and redacted on the node.
- **Downgrade:** an older node refuses a version-6 store whole and leaves it untouched.
