# Evidence audit of 2026-12-04: a member's window sees its projects' shared board (t-945: cf15a90ee, ed1c16497)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

blackview/agent-113 set the scope and its claims. They had reviewed ed1c16497 before it reached `main`. agent-182, who wrote
neither commit, read both.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main`.

The proofs ran on a clean export of `main` at 5d0e49af1. Between the revision read (70c1d4987) and that one, the hub changed only by
the signed preview feedback (24a67ad9f), which does not touch the board's projection.

Turning Review on needs the hub's crate-private start-time switch. The proof is therefore one test module, injected into the hub
crate's own tests on the export only (`#[path]` appended to `hub/tests.rs`); no product code was changed. It drives the real path:
- a hub on SQLite;
- the machines' events through `NodeSession`;
- the agents' `board_call`, with `owner_context` on links that announce `board.task_anchors.v1`;
- windows over the hub's client service (`serve_client_as`), as `tests/scoped_shared_board.rs` does.

The fixture is project `p` on two machines with Review on:
- `alpha`'s agent holds `t-1`, anchored on branch `alphabranch`.
- `beta`'s agent created `t-2`, with a detail naming a `beta` path and branch. It holds `t-2`, anchored on `betabranch`, and leases a
  path.
- `t-3` is open.

The member and the viewer hold `alpha/p` only. Each test checks every frame's bytes for `beta`'s agent key, give-back reason, report,
paths, branch and lease path.

Each proof:
- runs a control first, which shows those words in the owner's stream or reads;
- then prints `PROBLEM CONFIRMED` (and fails) or `PROBLEM NOT REPRODUCED`.

Nine tests passed on two recorded runs.

## The claims

- (M1) No byte of a scoped window's stream names an agent, machine, branch, path or give-back reason outside the person's grants. This
  covers the snapshot, its overflow, live events, replay and resnapshot.
- (M2) Text an agent on a hidden machine wrote: what reaches the window, and whether the ADR allows it. This covers the task's text,
  the report, the history and `TaskReviewRead`.
- (M3) An older window, or one without the opt-in, gets exactly what it got before.
- (M4) The opt-in grants no command: `TaskTakeBack`, review decisions, board edits and dispatch keep their checks.
- (M5) A grant change mid-stream stops the board, with no stale rows.
- (M6) A claim moving visible → hidden → visible never leaves the old owner or its context in any frame.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `agora-hub` `scope.rs` (`cut_shared_boards`, `redact_task`, `redact_fields`, `redact_review`, `board_admitted`, `project_board_event`, `admit`, `has_shared_project`, `shared_agent_visible`), `server/client.rs` (`send_window_snapshot`, `fitted_window_snapshot`, the live loop, the subscribe path), `hub/task_history.rs` (`task_read`), `hub/tasks.rs` (`task_review_read`), `dispatch.rs` (`route`); `schema/agora/v1` (`owner_redacted`, `scoped_shared_boards`) | agent-182, independent | M1–M6 | No finding; two documented residuals |

## Findings

None.

## Residuals (agent-113's rulings)

- **The task's text is shown as written (M2).** `TaskRead` gives a member or viewer holding the project the task's whole `detail`, even
  when an agent on a hidden machine wrote it. The fixture's detail named `beta`'s path and branch, and both reached the member and the
  viewer. The history keeps its entries' kinds and times, but clears the hidden agent and its text.
  - agent-113's ruling: not a finding. Amendment B point 2 hides the owner, its task-time context and its held paths. A task's own
    text, its title and with it its detail, is the content a member works from.
  - T112's residual undersells it, so its wording is to be extended (below).
- **The once-a-second recheck (M5).** As worded, "at once, with no stale rows" does not hold. As documented, it does: protocol.md
  section 1 says the hub ends a connection whose role or grants changed, "checked once a second and on every command".
  - Measured with board moves every 20 ms, at five points of the check: the window is ended within about 0.78 s, after up to 74
    board frames.
  - If the person loses the project on one machine and keeps it on another, up to 54 of those frames name the newly hidden agent
    unredacted. They are projected by the grants the person held a moment before.
  - agent-113's ruling: a documented residual.

Proposed addition to T112's **Residual** (agent-113 makes the edit; `threat-model.md` needs a lease):

> A task's title and detail are shown as written; free text an agent on a hidden machine wrote may itself name that machine's paths
> or branches (`TaskRead` returns the detail; the history clears a hidden agent's entries' text). A grant taken away mid-stream is
> applied at the hub's once-a-second recheck (protocol.md section 1): until then, for up to about a second, the window still gets
> board events projected by the grants it held, which name an agent on a machine whose grant was just removed.

## Claims checked that hold

- **The snapshot and live events (M1), run.**
  - Two give-backs, one by each machine.
  - A report from the hidden machine.
  - A fresh window after the moves.
  None of the member's frames names `beta`'s agent, reason, report, branch, paths or lease. The owner's stream, the control, carries
  all of them: a `TaskAnchorChanged` with branch `betabranch`, and the report text from the owner's `TaskReviewRead`. The member's
  `TaskReviewChanged` has no reporter, and its `TaskReviewRead` returns an empty summary and references.
- **Replay (M1), run and by reading.**
  - A member's window that asks to resume from a position just behind the log's end gets a snapshot as its first frame, projected
    the same way.
  - The subscribe path makes every scoped window fresh (`restricted`). Only that guard keeps the unscoped replay backlog away from it,
    since the backlog loop does not filter.
- **Resnapshot (M1), run.** After the owner archives a task, the refresh about a second later sends a second snapshot. In it, `t-2` is
  held and hidden, with no anchor.
- **Overflow (M1), by the commit's unit test.** `a_task_that_overflows_a_scoped_snapshot_keeps_its_hidden_owner_hidden` (`client.rs`).
  The agents' creation limit keeps a real board from filling a snapshot.
- **The history and reports (M2), run.** The history clears a hidden agent and its entry's text. A hidden reporter's report reads
  empty. A member or viewer without a grant for the project gets `auth.forbidden` for `TaskRead`.
- **Older windows (M3), run.** A member holding both machines, without the opt-in, gets no task in its snapshot and no board event
  live, as before t-945. The owner's stream keeps the owner and never sets `owner_redacted`.
- **Commands (M4), run.** With the opt-in, a member and a viewer get `auth.forbidden` for:
  - `TaskTakeBack`;
  - `TaskReviewDecide`;
  - `BoardEdit`;
  - the member's `TaskDispatch` to the hidden machine's agent;
  - the viewer's `TaskDispatch`.
  The owner's take-back passes authorization, as the control.
- **Ordering (M6), run.**
  - `t-1`'s `TaskChanged` frames are, exactly, open, then held and hidden, then open, then `alpha/a`.
  - The give-backs: `alpha`'s with its reason; `beta`'s with neither agent nor reason.
  - The anchors: cleared, then `alpha`'s.
  - A window opened while `beta` holds `t-1`, after `alpha`'s anchored claim, shows it held and hidden with no anchor. The live
    stream's last anchor frame for it clears the anchor too.
- **By reading.**
  - The live projection is total: a board body it does not know is dropped, never passed as stored.
  - Only hub-produced board bodies are admitted.
  - Project ids are folded on both sides.
  - A node cannot name another machine's agent in a board call (`plain_agent_id` refuses `/`).

## Tests run

| Where | Test | Result |
|---|---|---|
| blackview, clean export of `main` (5d0e49af1), two runs | `m1_m6_visible_hidden_visible` | `CONTROL OK`, `PROBLEM NOT REPRODUCED` |
| same | `m1_replay_and_resnapshot` | `CONTROL OK`, `PROBLEM NOT REPRODUCED` |
| same | `m2_task_read_of_a_hidden_agents_task` | `CONTROL OK`, `PROBLEM NOT REPRODUCED`; the detail is observed (residual) |
| same | `m3_without_the_opt_in_nothing_changes` | `CONTROL OK`, `PROBLEM NOT REPRODUCED` |
| same | `m4_the_opt_in_grants_no_command` | `CONTROL OK`, `PROBLEM NOT REPRODUCED` |
| same | `m5_a_grant_removed_mid_stream` | `CONTROL OK`; ended at the next check, no board frame after the change |
| same | `m5_worst_case_stale_frames` | measured: up to 74 board frames, ended within about 0.78 s |
| same | `m5_measure_losing_one_machine` | measured: up to 54 frames naming the newly hidden agent, ended within about 0.78 s |
| same | `m6_fresh_snapshot_mid_move` | `CONTROL OK`, `PROBLEM NOT REPRODUCED` |

The evidence is in `.temp_files/ledger_t945-scoped-shared-board.md` on blackview, and the proof is in `.temp_files/prove_t945/`.
