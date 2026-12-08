# Evidence audit of ADR-0155 per-card boards (t-4544)

Date: 2026-12-08. Baseline: `a6ae2619f`. Roadmap: M1.5, review debt. The auditor, blackview/agent-206, had written none of the code at this baseline.

## Scope and method

The audit followed [ADR-0155](../adr/0155-project-leaders-roles-and-presets.md),
[ADR-0148](../adr/0148-people-shape-the-board-and-agents-can-give-a-task-back.md), and the [mesh tool contract](../specs/mesh-tools.md).
Each finding has a passing control, two failing runs against baseline production code, a regression test that failed before the patch,
and a separate verification run covering nearby cases. Rust uses the workspace's pinned 1.99.1 toolchain. Web tests use the app's Vitest
runner and the build uses TypeScript and Vite. Temporary proof output stays in the ignored `.temp_files/t4544/` directory.

| Scope | Checks |
| --- | --- |
| Team statements | Reviewed successive versions, whole-team restatements, reconnect and handover routing, and the window's local-writer and shared-team keys. |
| Leader gives | Reviewed board and project selection, the leader's current run, writer and receiver checks, and queued gives at a version change. |
| Review independence | Checked retained provenance on restore, same-board reference remapping, and links whose reviewed card was purged. |
| Role presets | Checked locale, project and writer selection, the owner's role confirmation, and expiry while the Team tab stays open. |
| Node-local and shared boards | Reviewed local adoption, handover capability checks, joining, and hub-side task and team restoration. |

## Findings

### T4544-1. Pending role presets stayed visible past their deadline

ADR-0155 decision 10 makes the Team tab responsible for pending role starts. The [Team tab contract](../ux/task-board.md#team) keeps
them for ten minutes. The tab filtered expired rows when it rendered. A pending start could stay visible indefinitely in a quiet tab
because its deadline did not trigger a render.

The React regression in `projectTeamStart.test.tsx` drives two pending starts with a fake clock. Both were visible after the first
deadline on two baseline runs. The Team tab now uses its deadline timer to render at the earliest pending expiry. The regression
checks that the first entry goes away, the second remains until its own deadline, and the final empty state appears. The verifier
also exercises the ordinary Starting, Waiting to connect, and role confirmation flow. Chromium confirmed the pending rows cleared
in both themes and captured the Team tab before and after the deadline.

### T4544-2. Merging stored boards dropped a review's reference to a purged card

The mesh contract keeps a review's provenance after the card it reviews is gone. A single stored board restored that review intact.
Merging it with another spelling of the project dropped the reference even though the review and its recorded authors remained.

The hub regression `a_merged_review_keeps_the_reference_to_its_purged_task` checks the stored review row before and after a merge.
Both baseline runs lost the reference. The merge now uses the same ID mapping for review links and dependencies. A reference to a
missing card stays reserved, with a different unused ID when another board has a live card with that ID. The verifier also checks
that a reference to a retained card follows its new ID and that dependencies remain attached to their own board's cards.

## Validation

- Both original proofs passed after the fixes. Each verifier passed on three consecutive runs.
- `cargo test --locked -j4 -p agora-hub --no-fail-fast -- --test-threads=4` passed 1,484 tests with 22 ignored. The mesh library
  suite passed 154 tests with one ignored. The node's `mesh_server::team_tools_tests` and `mesh_server::hub_team::tests` passed all
  15 focused tests, including board handover, team statements, and leader gives.
- `cargo clippy --locked -j4 -p agora-hub --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `scripts/check-docs.sh`, and
  `git diff --check` passed.
- `npm test` passed 4,143 tests in 443 files. `npm run typecheck` and the production build passed. Chromium's gallery with the clock
  advanced through expiry showed three pending starts before the deadline and zero after it in both themes.
- Independent review by blackview/agent-204 covered the code, tests, and Team tab documentation.

## Existing boundaries

- The initial Rust build hit the temporary filesystem's quota and was retried with the build target on disk. A broad node test
  run was stopped when an unrelated chat property test stopped progressing. The focused node suites passed on a fresh run.
- The intentional refusal to join a second nonempty team into a shared board that already has a team remains covered by the accepted decision.
- The role presets' guide-version pin and compatibility of older windows without team restatements remain tracked in [follow-ups](../backlog/follow-ups.md).
- The broader roadmap item remains open for its other scopes.
