# Evidence audit: an adapter's clean exit and the box_not_empty startup refusal (t-6490)

Date: 2026-12-12. Baseline: `96cad3d63` (main). Machine: blackview, Linux x86_64. The auditor (agent-227) wrote none of the audited
code (t-6430 by agent-225, t-6447 by agent-42).

## Scope

- t-6430 (`9ad612e80`): `crates/agora-node/src/supervisor/adapter.rs` (`poll_adapters`: the output's end, the status read again
  before a restart, `clean_end`, `finish_adapter`), `supervisor/launch.rs` (`schedule_adapter_restart`, `gave_up_status`),
  `supervisor/lifecycle.rs` (`stop_detached`), `daemon/node.rs` (what an `Exited` ends: approvals, skip cards, the spawner, the mesh),
  `daemon/workers.rs` (`chat_event`), `crates/agora-adapters/src/acp/mod.rs` (`run_in`: when the bridge ends with 0),
  `agora-adapters/src/host.rs` (`Adapter::exit_status`, `kill_and_reap`, `let_go`, the writer), `agora-node/src/holder.rs` and
  `crates/agora/src/hold.rs` (a held adapter's status).
- t-6447 (`fa7664d7c`): `crates/agora-node/src/spawn.rs` (`deliver_at_startup`, `box_refusal`, `deliver_by_rule_seen`),
  `supervisor/config.rs` (`look`: `ready`, `holds`), `mesh_notice.rs` (`Skip::from_refusal`), `control/execute.rs` (the only caller),
  the window's first message (`apps/web/src/readyAgent/instruction.ts`), `locales/*/errors.ftl`, and the `[[ready]]`/`[[typed]]` rules
  of `manifests/agents/claude-code.toml`.

## Method

Finding numbers would start at F2710. A finding counts only with a proof that fails on the baseline after a control that passes, run
twice. The lead's list: an adapter or ACP agent that crashes but exits 0 and is never restarted; an unknown status read as clean; a
finished adapter agent leaving approvals or chat state waiting; a held adapter's status path; `box_not_empty` misfiring on a
placeholder or a dialog, or blocking a prompt the person wanted through.

## Findings

None. Every point below was read and holds on the baseline; no candidate reached a proof, so no behavior was changed.

## Read and found to hold

- **Only 0 with no signal is clean.** `clean_end` needs `code == Some(0)` and no signal. A status not known within the 50 ms goes the
  crash way (state unknown, `AdapterCrashed`, a restart). At the restart it is asked again without waiting, and only a 0 then
  finishes it. A held adapter whose holder never said how it ended (the reader gives up after `PIPE_EOF_READS`) stays unknown, so it
  is restarted, never finished.
- **A held adapter's status** is only what the holder said with the output (`hold.rs` `PipeAgent::state`, from the holder's own
  wait), read without a call over the link under the supervisor's lock. A node taking up a held adapter that ended with 0 while no
  node was there finishes it, as the process that ran it said.
- **The ACP bridge ends with 0 only for its agent's own 0 after a session began, with no failure.** A failure is set for:
  - an over-long line;
  - a full writer;
  - an answer gone overdue (the agent is killed first).

  An error while handling the agent's output returns an error, and so does a failed write of the end to the node. The node's own end
  of the bridge (its input closed, or a stop) is the node's doing: the entry is taken out first (`stop_detached`, a restart,
  `let_go`), so its end is never read as the agent's. The node closes the bridge's input only in `kill_and_reap` and `let_go`; a
  write error means the bridge is gone already. The shipped structured kinds (`wrongstack-acp`, `opencode-acp`, `antigravity-acp`)
  all run through the bridge. An agent that exits 0 in the middle of a turn is the `/exit` case itself; the adapter protocol leaves
  faults to non-zero statuses (`docs/specs/adapter-protocol.md`).
- **Nothing is left waiting after a clean end.** `finish_adapter` clears the restart, the launch's Git file and the process (the drop
  under the lock is what a restart already did). The node's `Exited` handling:
  - cancels the approvals and their chat cards, and withdraws the skip cards;
  - ends the spawner's slots and waiting start (`spawner.agent_ended`), and stops the chat's working mark (`chat_event`);
  - takes the agent off the mesh as `finished` (`leave_ended`).

  The prompts queued for the next turn go as `PromptsDropped` when the output ends, and a dispatch not delivered is given back by the
  dispatch tick (the agent no longer runs). A later Stop answers `already_ended`.
- **`box_not_empty` only renames a refusal.** `box_refusal` is pure and maps `NotReady` alone, and only when the last look saw an idle
  state, no `[[ready]]` match and a `[[typed]]` match. Nothing more is refused than before. It is never typed into a box, and a notice
  keeps `NotReady` (`Skip::from_refusal`). The kinds' `[[typed]]` rules leave out the placeholder (`Try "…"`) and the dialogs (`not`
  on `Do you want`, `Enter to confirm`, `Esc to cancel`), and a dialog's state is not idle. The window's first message still sends
  again after it (`RETRY` holds `agent.blocked`; only `typed` stops it), so it goes once the person clears the box, within its five
  minutes. The words are in en and tr `errors.ftl` and `error-codes.md`.

## Observations (not findings, nothing proven)

- `supervisor/launch.rs` `gave_up_status`: its comment said "An adapter does not end on its own". Since t-6430 one does, but a
  given-up end is still always a failure, so the comment's conclusion and the code held; only its reason was out of date. The comment
  is corrected in the commit of this report.
- A clean end whose status is not known within 50 ms, on an adapter that has already used its whole restart budget, is reported as
  given up (`GaveUp`, exit 1) before the status is read again. It needs earlier crashes in the same run plus a bridge whose output
  closes 50 ms before its process ends (the bridge writes its end, then returns). A late status on an adapter with budget left first
  shows `AdapterCrashed` and `Restarting`, then `Exited`. Recorded in `docs/backlog/follow-ups.md` for a fix with a proof.

## Validation

- Proofs, regression tests, verifier: NOT RUN (no candidate reached a proof).
- Scope tests: NOT RUN (only a comment changed). `rustfmt --check` on `supervisor/launch.rs` and `cargo clippy -p agora-node
  --all-targets -- -D warnings`, `scripts/check-docs.sh` and `git diff --check`: see the commit.

## Boundaries

No real agent, adapter or account was run. What a shipped ACP agent does on its own faults (whether one exits 0) cannot be checked
here; the adapter protocol and the bridge put any non-zero or signalled end on the crash path.
