# Refusal messages in English and Turkish (t-13526)

Source review on `7979a7389` and Windows checks in a private export updated to `bb9f8f66d`. The 256 stable
[error codes](../specs/error-codes.md) match `ErrorCode` and both error catalogs. The keys and
variable names agree. The window uses its own error bundle. For the terminal client and command line,
`agora-i18n/src/catalog.rs` loads the shared errors before the command, notification and terminal
labels. None of those later files shadows an error key in either language.

## Reading the table

- **Window** gives the shared formatter result with the documented parameters, then with only
  `node_id` and `agent_id`, as in Activity. Each pair is English/Turkish. A dash means the caller
  needs its own fallback. The probe ran the body of `apps/web/src/net/errorText.ts` with the web
  Fluent library and one language loaded at a time, so English could not hide a missing translation.
  It supplied example strings for the same required parameters as `errorText.test.ts`. This checks
  the default branch of a selector, not every possible value.
- **TUI** and **CLI** show catalog coverage for the shared paths in `agora/src/tuicmd/mod.rs`
  and `Say::remote_error_text` in `agora/src/main.rs`. Both turn dots into dashes. The CLI prints
  the code alongside the message. A missing Rust argument can render as a blank value.
  **TR** means that both the Turkish template and the web probe with all arguments were present.
- **Source** marks references in node (N), hub (H), other Rust (R) or web (W) production files.
  These are literal, key or variant matches, including readers. A hit does not prove a sender.
  The table checks source and formatting. A shared formatter can handle codes for commands
  that an interface never offers. The checks did not trigger all 256 errors on all three clients.
- **Verdict** describes changes to the common messages. Screen-specific messages can take priority.
  The preview pane uses `net/preview.ts` for both unknown and expired previews. Its new wording
  also covers a suggestion that never opened. Image uploads use `net/attachImage.ts` and
  `components/composerImages.ts`. The per-message count is 6, concurrent uploads 16 and files
  kept by one agent 64, as in `agora-node/src/attachments.rs`. Account selection has its own
  messages in `net/accounts.ts`. The TUI supplies its own words for some role and clock refusals.

With only the machine and agent, the old formatter needed a fallback for 152 English and 153
Turkish codes. Now it needs one for 151 and 152. A missing folder path can be left out of
`agent.folder_changed` while keeping the instruction to check the folder. With all required
arguments both languages returned text for all 256 codes before and after the edits.

## Windows checks

The locale lint passed. The protocol and translation packages passed 481 tests with one ignored.
The command-line binary and twelve integration suites passed 698 tests. The web typecheck, build,
size and license checks passed. The complete web suite passed 6,772 tests with three workers.
An earlier four-worker run hit the theme editor’s five-second timeout and caught a changed offline
label in the preview selector. The selector keeps its original label. No deadline changed.

Headless Chromium reached all 190 entries in the reachability check. Selecting seven images
showed the six-per-message limit. In a separate run against a scratch machine and fake chat agent,
eleven messages carried 64 images. The next upload showed the 64-image limit in both themes.
The upload tests supplied the concurrent-upload and file limits as separate machine responses
and checked each refusal stopped after one attempt.

## Codes without a production Rust match

`agent.not_authenticated`, `adapter.signature_invalid`, `pair.insecure_transport`, `update.needs_approval`, `update.holder_incompatible`, `update.hub_put_back`, `hub.standby_behind`.

The specification explicitly reserves `agent.not_authenticated` and says `hub.standby_behind`
is no longer raised. No production match is weaker evidence for the others. The search excluded
the enum definition, test modules and comments. Nothing was removed or repurposed.

## Screen-specific messages

Each exception in the table applies to the named action. The workspace list and
cleanup use `agora-tui/src/workspaces.rs::error_key` and `agora/src/tuicmd/commands.rs`.
Unknown workspace failures show a general sentence and code. Forgetting an agent when a
timeout has no arguments gets its own sentence. For an invalid request the CLI first tries
the named field, including the Git checks for `directory.git_root`. Otherwise it uses the
standard message. In the window, removing a missing optional parenthesis is safe, but an
incomplete sentence is left to the caller. A translated bundle still loading can briefly show
English. The Turkish column describes the loaded bundle.

The install and update screens build their keys from the last part of each code in
`net/agentInstall.ts` and `net/agentSelfUpdate.ts`. W does not capture those generated
names. Update failures can also name an interrupted update or a program that no longer starts.
The CLI examples were checked against the candidate’s usage text and handlers. In particular,
the terminal used for a takeover must already be an owner device in the export. Locally trusting
a key after the export cannot add it to the saved owner list.

For named web overrides the table also lists the specific keys from `net/refusal.ts`,
`net/startRefusal.ts` and the direct returns in `net/give.ts`. If a start code has no
entry there and the launch handler has not handled it, the window uses `start-failed`.
The shared sentence is available only to callers that pass the refusal through to it.

## Coverage by code

| Code | Source | Window full, partial | TUI | CLI | TR | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| `auth.unauthenticated` | NHRW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `auth.forbidden` | NHRW | en/tr, en/tr (Preview role, `start-directory-forbidden`, `give-refused-forbidden`) | Cleanup / resume role | Catalog | Yes | Next step |
| `auth.device_revoked` | HR | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `protocol.unsupported_generation` | R | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `protocol.capability_missing` | NHRW | en/tr, –/– (Preview version, `refusal-unsupported`, `start-directory-unsupported`) | Cleanup unsupported | Catalog | Yes | Next step + window |
| `protocol.invalid_message` | NHRW | en/tr, en/tr | Catalog | Field or catalog | Yes | Unchanged |
| `protocol.producer_mismatch` | HR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `node.offline` | NHRW | en/tr, en/tr (Preview offline, `give-refused-offline`) | Cleanup offline | Catalog | Yes | Next step |
| `node.unknown` | HRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `node.online` | NHW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `node.timeout` | NHRW | en/tr, en/tr | Cleanup / forget timeout | Catalog | Yes | Next step |
| `node.policy_denied` | NHRW | en/tr, en/tr (Preview trust) | Catalog | Catalog | Yes | Command guidance |
| `node.resource_limit` | NHW | en/tr, –/– (`refusal-limit`, `start-limit`) | Catalog | Catalog | Yes | Unchanged |
| `remote.not_hub_machine` | HW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `workspace.unknown` | NRW | en/tr, –/– | Reopen list | Catalog | Yes | Unchanged |
| `project.not_found` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `worktree.dirty` | N | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `worktree.exists` | N | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `worktree.unmerged` | N | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `agent.not_found` | NHRW | en/tr, en/tr (`refusal-agent-gone`) | Catalog | Catalog | Yes | Unchanged |
| `chat.history_unavailable` | NRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `chat.history_changed` | NRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.kind_unknown` | NW | en/tr, –/– (`start-kind-unknown`) | Catalog | Catalog | Yes | Next step |
| `agent.install.index_invalid` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Unchanged |
| `agent.install.not_approved` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Next step |
| `agent.install.approval_mismatch` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Unchanged |
| `agent.install.download_failed` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Next step + window |
| `agent.install.checksum_mismatch` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Next step + window |
| `agent.install.signature_invalid` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Next step + window |
| `agent.install.needs_admin` | N | en/tr, –/– (Install) | Catalog | Catalog | Yes | Unchanged |
| `agent.install.disk_full` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Next step + window |
| `agent.install.verify_failed` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Unchanged |
| `agent.install.timeout` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Next step |
| `agent.install.unsupported_platform` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Next step |
| `agent.install.unsupported_format` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Next step |
| `agent.install.not_offered` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Unchanged |
| `agent.install.in_progress` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Unchanged |
| `agent.install.revoked` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Next step |
| `agent.install.downgrade` | NR | en/tr, –/– (Install) | Catalog | Catalog | Yes | Next step |
| `agent.update.no_updater` | NW | en/tr, –/– (Update) | Catalog | Catalog | Yes | Next step + window |
| `agent.update.policy_off` | N | en/tr, –/– (Update) | Catalog | Catalog | Yes | Unchanged |
| `agent.update.not_approved` | N | en/tr, –/– (Update) | Catalog | Catalog | Yes | Next step |
| `agent.update.approval_mismatch` | N | en/tr, –/– (Update) | Catalog | Catalog | Yes | Next step |
| `agent.update.running` | N | en/tr, –/– (Update) | Catalog | Catalog | Yes | Next step |
| `agent.update.in_progress` | N | en/tr, –/– (Update) | Catalog | Catalog | Yes | Unchanged |
| `agent.update.failed` | N | en/tr, –/– (Update) | Catalog | Catalog | Yes | Next step + window |
| `agent.update.timeout` | N | en/tr, –/– (Update) | Catalog | Catalog | Yes | Next step + window |
| `agent.update.probe_failed` | NW | en/tr, –/– (Update) | Catalog | Catalog | Yes | Unchanged |
| `agent.publisher_revoked` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `agent.sandbox_unavailable` | N | en/tr, –/– | Catalog | Catalog | Yes | Command guidance |
| `agent.not_authenticated` | — | en/tr, –/– | Catalog | Catalog | Yes | List only |
| `agent.account_unavailable` | NRW | en/tr, –/– (Account reason) | Catalog | Catalog | Yes | Command guidance |
| `agent.sign_in_required` | NHRW | en/tr, en/tr (`start-needs-sign-in`) | Catalog | Catalog | Yes | Unchanged |
| `agent.sign_in.not_pending` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.sign_in.method_unknown` | NRW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `agent.sign_in.approval_mismatch` | NW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `agent.sign_in.busy` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.sign_in_confined` | NW | en/tr, en/tr (`start-sign-in-confined`) | Catalog | Catalog | Yes | Unchanged |
| `agent.session_not_found` | NRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `agent.session_in_use` | NRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.blocked` | NHRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.mode_unsupported` | NW | en/tr, –/– (`start-directory-agent-unsupported`) | Catalog | Catalog | Yes | Unchanged |
| `agent.option_forbidden` | NW | en/tr, –/– (`refusal-forbidden`) | Catalog | Catalog | Yes | Unchanged |
| `agent.option_invalid` | NW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `agent.option_unconfirmed` | NW | en/tr, –/– (`refusal-unconfirmed`) | Catalog | Catalog | Yes | Next step |
| `agent.start_not_granted` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.start_policy` | N | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `agent.start_quota` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `agent.setting_unknown` | NW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `agent.setting_invalid` | NW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `agent.running` | NHW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.not_interrupted` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `agent.session_missing` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.folder_changed` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `agent.parent_not_running` | NW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `agent.still_running` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `approval.expired` | NRW | en/tr, –/– (`approval-clock-off`) | Resume clock | Catalog | Yes | Next step |
| `approval.signature_invalid` | NHRW | en/tr, en/– (Preview trust, `approval-not-trusted`) | Cleanup trust | Catalog | Yes | Unchanged |
| `approval.grant_required` | NHRW | en/tr, –/– (`give-refused-grant`) | Catalog | Catalog | Yes | Unchanged |
| `approval.scope_forbidden` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `approval.scope_unavailable` | NRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `approval.always_only_forbidden` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `approval.adapter_outdated` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `approval.signature_required` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.no_reply` | NRW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `agent.reply_unsupported` | NRW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `agent.transcript_unavailable` | N | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `device.unknown` | H | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `device.key_mismatch` | NH | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `device.untrusted` | N | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `device.signature_invalid` | NHW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `device.endorsement_expired` | NH | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `device.not_in_scope` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `device.revoked` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `device.trust_file_unreadable` | NR | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `lease.held` | NHR | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `board.unavailable` | NHRW | en/tr, –/– (`refusal-board-unavailable`) | Catalog | Catalog | Yes | Unchanged |
| `board.full` | NHRW | en/tr, –/– (Board limit) | Catalog | Catalog | Yes | Unchanged |
| `board.subtasks_unavailable` | NHR | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `board.not_allowed` | H | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `board.recover_not_needed` | HW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `board.recover_mismatch` | HW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `mesh.recipient_unknown` | NHRW | en/tr, –/– (`give-refused-other-project`) | Catalog | Catalog | Yes | Unchanged |
| `mesh.recipient_remote` | R | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `mesh.rate_limited` | NHR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `mesh.body_too_large` | NHRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `mesh.bad_argument` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `mesh.too_many_refs` | HR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `mesh.too_many_asks` | NR | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `mesh.timeout` | NR | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `mesh.folder_not_allowed` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `mesh.remote_helpers_off` | H | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `share.refused` | NHRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `share.secret_missing` | NW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `share.unknown` | NH | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `mesh.helper_limit` | N | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `mesh.start_denied` | N | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `mesh.unavailable` | NR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `task.not_found` | NHRW | en/tr, –/– (`refusal-task-gone`) | Catalog | Catalog | Yes | Unchanged |
| `task.not_open` | NHRW | en/tr, –/– (`refusal-task-taken`) | Catalog | Catalog | Yes | Unchanged |
| `task.review_stale` | RW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `task.review_pending` | HW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `task.finish_stale` | NHRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `task.finish_has_open_subtasks` | RW | en/tr, –/– (`refusal-task-open-subtasks`) | Catalog | Catalog | Yes | Unchanged |
| `task.reviewer_is_author` | R | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `task.subtask_limit` | R | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `task.blocked` | RW | en/tr, –/– (`refusal-task-blocked`) | Catalog | Catalog | Yes | Unchanged |
| `task.not_owner` | NHR | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `task.checkpoint_missing` | NHW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `task.checkpoint_unreachable` | NHW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `task.checkpoint_ref_locked` | NW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `task.leases_held` | NHRW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `task.transfer_reused` | NHRW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `team.joining` | NHRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `team.not_leader` | NH | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `team.grant_expired` | NH | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `team.grant_refused` | NH | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `lease.not_found` | NR | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `lease.invalid_path` | NR | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `files.not_found` | NR | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `files.too_large` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `files.outside_root` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `files.secret` | NRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `files.folder_exists` | NW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `files.folder_name` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `git.clone_address` | N | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `git.clone_auth` | NW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `git.clone_failed` | NW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `git.clone_target` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `github.binding_read_only` | N | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `github.gh_missing` | N | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `github.gh_logged_out` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `github.remote_not_github` | NW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `github.repository_mismatch` | N | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `adapter.signature_invalid` | — | en/tr, –/– | Catalog | Catalog | Yes | List only |
| `adapter.crashed` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `adapter.agent_exited` | NRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `adapter.agent_refused` | NR | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `adapter.option_refused` | NR | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `adapter.permission_unanswerable` | NR | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `adapter.no_answer` | NRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `pair.closed` | HR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `pair.limit` | H | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `pair.expired` | HRW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `pair.mismatch` | H | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `pair.denied` | N | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `pair.unknown` | HR | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `pair.state` | HRW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `pair.insecure_transport` | — | en/tr, en/tr | Catalog | Catalog | Yes | List only |
| `pair.name_unverified` | NR | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `pair.names_missing` | H | en/tr, –/– | Catalog | Address settings | Yes | Command guidance |
| `pair.discovery_unconfirmed` | R | en/tr, en/tr | Catalog | Terminal confirmation | Yes | Unchanged |
| `pair.ca_mismatch` | NR | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `preview.port_refused` | NW | en/tr, –/– (Port reason) | Catalog | Catalog | Yes | Window |
| `preview.limit` | NW | en/tr, en/tr (Preview count) | Catalog | Catalog | Yes | Unchanged |
| `preview.expired` | NW | en/tr, –/– (Preview missing) | Catalog | Catalog | Yes | Window |
| `preview.unknown` | NHW | en/tr, –/– (Preview missing) | Catalog | Catalog | Yes | Next step + window |
| `preview.unavailable` | NHW | en/tr, en/tr (No origin or generic) | Catalog | Catalog | Yes | Next step |
| `agent.option_unknown` | NW | en/tr, –/– (`refusal-unknown-option`) | Catalog | Catalog | Yes | Next step |
| `agent.queue_full` | NRW | en/tr, –/– (`prompt-queue-full`) | Catalog | Catalog | Yes | Unchanged |
| `agent.run_changed` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.prompt_unsupported` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `agent.input_conflict` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `agent.input_unknown` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `agent.approval_needed` | NRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `enroll.renew_refused` | NH | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `task.dispatch_limited` | HRW | en/tr, –/– (`give-refused-limited`) | Catalog | Catalog | Yes | Unchanged |
| `agent.program_missing` | NW | en/tr, –/– (`start-program-missing`) | Catalog | Catalog | Yes | Unchanged |
| `theme.catalog_off` | HW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `theme.not_found` | HW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `plugin.not_found` | H | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `plugin.catalog_off` | H | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `settings.too_large` | HW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `settings.stale` | HW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `rate.limited` | NHRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `task.pickup_off` | NH | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `task.pickup_stale` | NH | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `agent.report_refused` | NR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `agent.ask_refused` | NR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `approval.answered_elsewhere` | N | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `update.needs_approval` | — | en/tr, en/tr | Catalog | Catalog | Yes | List only |
| `update.not_newer` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `update.signature` | NHRW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `update.manifest` | NHRW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `update.busy` | NHW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `update.too_large` | NRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `update.supervisor_too_old` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `update.holder_incompatible` | — | en/tr, en/tr | Catalog | Catalog | Yes | List only |
| `update.failed_before` | N | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `update.not_available` | NHW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `update.channel` | NRW | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `update.feed_unreachable` | HRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `update.hub_not_newer` | R | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `update.hub_put_back` | — | en/tr, –/– | Catalog | Catalog | Yes | List only |
| `node.restart_too_soon` | NRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `flow.not_enabled` | NHW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `flow.budget_spent` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `flow.policy_off` | N | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `flow.check_refused` | N | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `flow.check_timeout` | N | en/tr, –/– | Catalog | Catalog | Yes | Next step |
| `job.limit` | N | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `job.unknown` | NW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `job.not_yours` | N | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `job.refused` | N | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `attach.too_large` | NW | en/tr, –/– (8 / 32 MB) | Catalog | Catalog | Yes | Next step |
| `attach.too_many` | NW | en/tr, –/– (6 / 16 / 64) | Catalog | Catalog | Yes | Window |
| `attach.type_unsupported` | NW | en/tr, en/tr (Formats) | Catalog | Catalog | Yes | Unchanged |
| `attach.unknown` | NW | en/tr, en/tr (Generic upload) | Catalog | Catalog | Yes | Unchanged |
| `flow.stale_version` | NHW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `flow.overlap` | NHW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `flow.too_many` | NHRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `hub.record_invalid` | NHRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.record_untrusted` | NHRW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.record_stale` | NHRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `hub.record_conflict` | NHRW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `hub.record_other_group` | NHR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.superseded` | NHR | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `hub.takeover_no_record` | HR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.takeover_not_owner` | R | en/tr, en/tr | Catalog | Catalog | Yes | Command guidance |
| `hub.takeover_other_group` | R | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.takeover_serving` | R | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.standby_invalid` | H | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.standby_untrusted` | HW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.standby_stale` | HW | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `hub.standby_unknown_machine` | HW | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.standby_other_group` | H | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.standby_not_allowed` | HR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.standby_schema` | HR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.standby_behind` | — | en/tr, –/– | Catalog | Catalog | Yes | List only |
| `hub.lease_lapsed` | H | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `hub.event_divergent` | NH | en/tr, –/– | Catalog | Catalog | Yes | Unchanged |
| `mesh.outside_agent` | NR | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `agent.node_restart_needed` | NW | en/tr, –/– (`start-node-restart-needed`) | Catalog | Catalog | Yes | Unchanged |
| `open_url.refused` | NR | en/tr, en/tr | Catalog | Catalog | Yes | Unchanged |
| `browser.gone` | NHRW | en/tr, en/tr | Catalog | Catalog | Yes | Next step |
| `internal` | NHR | en/tr, –/– | Catalog | Catalog | Yes | Next step |
