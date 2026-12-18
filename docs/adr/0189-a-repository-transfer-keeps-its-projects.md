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

## Build note (t-10323, 2026-12-18)

Built for the release before the transfer, in one change with every reader below: a table that changed ids without them would
orphan what is stored under the old id.

- **`agora-core`.** `KNOWN_MOVES` holds the first entry. `normalize_remote` and `fold_project_id` name a moved repository where it
  lives now, and `same_project` compares through them. A chain (A→B→C) is followed to its end, bounded by the table's length, so
  a cycle cannot loop. `former_ids` gives the ids a project had before, nearest first, for reading a value stored under one of
  them. The tests give a table of their own (`moved_in`, `former_in`, `fold_in`, `same_in`): chains, a cycle, another root and
  another name. The three ADR-0115 tests that used this repository's URL use a neutral example now.
- **Identity, not address (t-10616, after 0.3.85).** The table names a project, never where to reach it: 0.3.85 asked GitHub for
  `agorawing/agora` (which does not exist before the transfer) and every machine's GitHub read failed. `normalize_remote_address`
  is `normalize_remote` without the table; the one caller that talks to GitHub (`agora-node` `github_repository`, the `gh` read of a
  folder's `origin`) uses it. Project ids keep the table.
- **Fold on read, nothing rewritten.** A value stored under an old id is read under the new one, and a write goes under the new
  id. A downgraded release still reads what it wrote.
- **Statements the owner signed (the leader's decision (A), 2026-12-18).** A statement signed under a former id of the project
  holds for the project under its new id. Its signature is still checked over the bytes as signed, and nothing is re-signed. One
  signed for another repository (another root, or another name) never holds. This is what approval grants already did
  (`grants.rs`, ADR-0115). The fold touches the project field only. A statement under the old id that names another run, flow,
  step, task or agent, or whose bytes changed after its signature, still fails, as the tests of `hub_team.rs` and `flow_checks.rs`
  show.
- **An entry is only safe when the old owner's namespace is controlled by the same party.** A repository created later at the old name
  with the same root commit is read as the moved one (the sentence is on `KNOWN_MOVES` too).
- **When a former id and the new id both hold a value, the new id's wins.** Nothing is merged, and a stale old row never overrides a
  newer one. Tests: quota, pickup, project notices, drafts, and the Review request. Turning Review off drops the requests kept under
  the former ids too, so the hub's look never turns it on again (ADR-0125 Amendment C).
- **Going back to an older release.** Before the node first rewrites its board's store under folded ids, it keeps the store as it
  was, once, in `local-task-boards.json.before-0189` beside it. The copy is owner-only, durable, never overwritten and within the
  store's own bound. If it cannot be written, the board does not open and the store stays as it is. This fails closed on purpose: the
  same condition (a full disk, a read-only data folder) also keeps the store's own commit at the end of that open from being written,
  and the next open tries again. The node's log says why ("the board's folder is full or not writable"), and the error is never one
  that sets the store aside as damaged (`a_fold_whose_copy_cannot_be_kept_leaves_the_store_and_refuses_the_board`). A release before this one reads
  that copy when it is put back in place by hand. The hub's values are never rewritten, so an older hub reads them as before.

### Every per-project key, and its status

So that the next move is a lookup, not an audit. *Covered* means it was already folded. *Fixed* means it now reads under former
ids, with a test that stores the value under the old id and reads it under the new one, and a proof that the test fails without
the fix. *Left* gives the reason.

| Store | Key | Status |
| --- | --- | --- |
| hub | the shared board `board.<project>`, its set-aside copies `board-set-aside.<project>.` and recovery | covered: the ADR-0115 spellings merge (merged once, the old record kept for a downgrade); recovery folds its argument |
| hub | events, view, snapshots, board calls | covered: `projection::fold_event` and the board fold every id they read; `an_older_nodes_moved_project_id_is_one_project_with_a_newer_nodes` (decision 5: an old-id node and a new-id node are one project in the view, the rebuilt view, membership and the board, and a command reaches each in its own spelling) |
| hub | team grants and roles (`users.rs`) | covered: folded on read |
| hub | `task_pickup.settings.<project>` | fixed: `store::project_setting`; `pickup_settings_saved_under_a_moved_projects_old_id_read_back_under_its_new_one` |
| hub | `quota.project.<project>` | fixed: read through `project_setting`, and the notice tick folds the key it scans (it fell silent under the old id), reading a row kept only under an older hub's case spelling as it is; `settings_saved_under_a_moved_projects_old_id_read_back_under_its_new_one`, `a_moved_projects_settings_kept_under_its_old_id_still_tell_its_agents` |
| hub | `notify-task-parent.<project>` | fixed; `notices_turned_on_under_a_moved_projects_old_id_stay_on_under_its_new_one` |
| hub | `github.drafts.<project>` | fixed: read under a former id, written under the new one; `a_github_draft_queue_kept_under_a_moved_projects_old_id_is_read_under_its_new_one` |
| hub | the review opt-in (`review_projects`) | fixed: each stored id folded, and turning Review off drops the former ids' requests too; `a_review_opt_in_stored_under_a_moved_projects_old_id_turns_on_under_its_new_one` |
| hub | `project_notices.settings.<project>` and the project's notices | fixed: settings and the notice pages read former ids too; `settings_and_notices_kept_under_a_moved_projects_old_id_are_read_under_its_new_one` |
| hub | `dispatch_provenance.<project>.<task>` | fixed: read, verified, settled and dropped under the key it is kept under; forgetting drops the former keys too; `provenance_kept_under_a_moved_projects_old_id_is_the_tasks_under_its_new_one` |
| hub | `github.investigation.<item>` and `github.investigation.source.<project>/<task>` | fixed: a former association is the item's task only while open and while its kept source names the same item (a merged board may number tasks anew); `an_investigation_opened_under_a_moved_projects_old_id_is_still_the_items_one_task` |
| hub | `task_pickup.outcome.<project>` and `task-transfer(-leader).<project>.<task>` | left: retry caches. A retry after the restart into this release is answered from the board's state now, and the rows age out |
| hub | `quota.project.<project>` signature | left: nothing to fold. The owner's signature is checked when the setting is made, and the row keeps none |
| hub | the audit trail | left: history, shown as recorded |
| window | project list, including pins and removals, and the usual start choice | fixed: values kept under a former id are found under the current id, and edits use the current id |
| window | project frame colours, including `user_settings` `frame_colours` | fixed: chosen colours and removal marks follow the project id, with machine colours still keyed by machine id |
| node | the local board `local-task-boards.json` | fixed: the store as it was is kept once in `local-task-boards.json.before-0189` before the first folded rewrite; `fold_moved` at open folds projects, rows, review setting, teams, flows, transfers and the configured projects; the next commit writes them so, at the same version and with the same fields. Two keys of one project: the folded one is kept; the other's cards are set aside (t-6454, reason `project`, holder told) when it holds nothing else, and otherwise it stays as stored. It is never merged or dropped, and the log and `agora doctor` (`board-project-former-id`) name it. Tests: `a_board_kept_under_a_moved_projects_old_id_opens_under_its_new_one`, `a_projects_review_setting_and_board_move_together`, `a_board_holding_both_ids_sets_the_old_ids_cards_aside_and_merges_nothing`, `an_old_id_holding_state_beside_the_new_one_is_kept_as_it_was_and_named` |
| node | a team's specialist catalogue (in the board's store) | fixed: `agora-mesh` `specialists::restore` compared the stored id exactly, so a folded board with specialists would not have opened |
| node | kept team statements (`hub-teams`) | fixed: kept under the folded id; a statement signed under a former id is taken (below) |
| node | start grants | fixed: kept under the folded id; when the file holds the project under both ids, the newer grant is in force and the other is logged as replaced |
| node | the ledger's recorded project | covered: `recorded_project` (`same_project`); the team and transfer checks that compared it exactly are fixed (below) |
| node | confirmed folder bindings, device project limits, GitHub bindings (`gh_config`) | covered: `same_project`; `a_binding_made_under_a_moved_repositorys_old_id_is_the_same_project` (decision 5: no "identity changed", the next confirmation writes the new id) |
| node | GitHub action attempts | covered by the ADR-0115 audit's slice N1 (`same_project`), tested for the move: an attempt recorded under the old id is the draft's and the item's, so it is never sent twice; `an_attempt_recorded_under_a_moved_projects_old_id_is_never_sent_twice` |
| node | a prepared GitHub action | left: its binding revision hashes the folded id, so an action prepared before the upgrade is refused once and prepared again. Nothing is sent |
| node | the GitHub state cache | covered: the cache check compares with `same_project` (`github.rs:617`, the ADR-0115 audit's slice N1) |

Browser settings follow the moves in [the JSON fixture](../../fixtures/project-moves.json). A core test checks the fixture
against `KNOWN_MOVES`. Reading browser storage alone leaves its keys untouched. Within one saved value the current id wins
over a former id, and changes made on different devices still merge by the stored time.

### Sites that compare a signed statement's or a record's project (decision (A))

Each has a test in which the statement or record under the old id holds under the new one, and one under another repository
(another root, another name) does not. Each test fails with the old comparison.

| Site | What | Test |
| --- | --- | --- |
| `agora-node/src/mesh_server/hub_team.rs:586` (`grant_holds`) | a team grant from the hub | `a_grant_and_a_flow_signed_under_a_moved_projects_old_id_hold_under_its_new_one` |
| `agora-node/src/mesh_server/hub_team.rs:395` (`take_record`) | a flow statement (an unfolded id was refused) | same |
| `agora-node/src/control/team.rs:166` (`grant_set`) | the owner's grant in a team command | `a_moved_projects_agents_and_a_grant_signed_under_its_old_id_take_team_commands` |
| `agora-node/src/control/team.rs:99, 180` | the ledger's agent for a role and for a grant's leader | same |
| `agora-node/src/shared_items.rs:240` (`covers`) | a shared item's scope | `a_scope_covers_its_project_and_kinds` |
| `agora-node/src/flow_checks.rs:485` (`start`) | the flow in force for a check | `a_flow_signed_under_a_moved_projects_old_id_runs_its_checks_under_the_new_one` |
| `agora-node/src/flow_checks.rs:602` (`end`, and `Ends::of`) | a stop or an end of a flow's checks, kept by the folded id: an end named under the old id ends them (fail toward stopping) | `a_stop_under_a_moved_projects_old_id_ends_its_running_check` |
| `agora-hub/src/project_names.rs:159` (`resolve`) | a project id the owner typed, folded before it is looked up | `a_moved_repositorys_project_is_found_by_its_old_id` |
| `agora-node/src/start_grants.rs:106` (`key`) | a start grant | `a_grant_signed_under_a_moved_projects_old_id_is_the_projects_under_the_new_one` |
| `agora-node/src/github/actions/delivery.rs:681` (`attempt_belongs_to_project`), `:685` (`prepared_action_matches_request`) | the attempts journal, the statuses and a prepared action (folded by the ADR-0115 audit's slice N1; the move rides on it) | `an_attempt_recorded_under_a_moved_projects_old_id_is_never_sent_twice` |
| `agora-mesh/src/specialists.rs:83` (`restore`) | a stored specialist catalogue | `only_the_bound_agent_and_revision_satisfy_the_pin` |
| `agora-node/src/control/transfer.rs:99` (`task_transfer_with`), `:176` (`leader_task_transfer_with`), `:583` (`task_checkpoint_probe_with`) | the ledger's agent for the owner's transfer, a leader's transfer and the hub's probe | `a_transfer_to_an_agent_recorded_under_a_moved_projects_old_id_passes_the_ledger`, `a_leaders_transfer_to_an_agent_recorded_under_a_moved_projects_old_id_passes_the_ledger`, `a_probe_finds_an_agent_recorded_under_a_moved_projects_old_id` |
| `agora-core/src/project.rs` (`same_project`) | the comparison itself: every name along a chain, never another root or name, a cycle answers | `a_statement_signed_under_any_name_of_a_moved_repository_names_it_and_no_other` |

These stay exact, because both sides are computed now or come from the same record: `control/execute.rs:740` (a restart plan and
the ledger), `control/execute.rs:2610` (a launch with an explicit prompt) and `local_board/promotion.rs` (the hub's folded id
against the folded board key).

One stays exact on purpose: the hub's `grant_checked` (`agora-hub/src/hub/teams.rs:105`). The window signs a new grant for the id the
hub shows it, which is the new id. A window still showing the old id is answered "invalid grant" once, and signs again after it
reloads.
