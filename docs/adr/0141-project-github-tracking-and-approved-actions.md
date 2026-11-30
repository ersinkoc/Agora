# 0141. Track GitHub work and approve actions from a project
Status: Accepted
Date: 2026-11-30
Accepted: 2026-11-30

## Context

A project can have checkouts and agents on several machines. Its project dialog is the place to see
its board and workspaces together. Repositories that use GitHub need a view of their pull requests
and issues, a way to give investigation to agents, and a way to decide what is sent back to GitHub.
The workflow for developing this repository remains documented in `AGENTS.md`.

## Decision

1. **Binding.** A project owner enables tracking by binding an existing project id to a GitHub
   repository and one machine. GitHub's numeric repository id fixes the binding through renames.
   A git remote can suggest a repository, and projects with a portable id can enter one by name.
   The machine operator enables the binding in node-local configuration. A browser or hub cannot
   choose credentials or direct the machine to a second repository. The first implementation targets
   GitHub.com and one repository per project. Machine replacement requires disabling the old binding
   and explicitly configuring the replacement. Pending approvals stay scoped to the old binding.
2. **Read-only monitoring.** The configured node checks open PRs and issues on a default five-minute
   interval, even when the project dialog is closed. It also checks on request from an authorized
   project member. Use a single poll in flight per binding, pagination with a visible limit, conditional
   requests where supported, and backoff for failures and rate limits. The node records the last
   successful result and forwards bounded summaries through the existing node-to-hub link. The hub
   applies the same project access as for board data. The project dialog shows PR and issue lists,
   draft and check status when available, last successful check and stale or partial state. The rail
   shows counts. Removing a binding removes its summaries from snapshots and replay projections.
3. **Credentials.** The configured node holds the GitHub App credentials and mints installation tokens
   scoped to the repository. Polls use read permissions. A write token is minted for the required
   permission only after approval. Secrets stay on the node and out of agent configuration, protocol
   messages, URLs and logs. Private repository summaries can be seen by the readers of the bound
   project, so setup must disclose that scope before enabling it. Bound GitHub calls use fixed API
   endpoints and validated identifiers. External titles, descriptions and comments are untrusted data.
4. **Planning and distribution.** A user can send a PR or issue to the project's existing task board to
   investigate it. The task carries a stable repository id, item number and item type. Repeated dispatch
   reuses the active task for the same item. The owner can give that task to an agent through the existing
   assignment flow. A report can propose an action from a typed list. The proposal and GitHub's own
   content confer no authority. A scheduled check refreshes data without launching agents or sending
   writes. Review of the investigation and approval of the GitHub action are separate decisions.
5. **Execution.** Start with posting a PR review (approve, request changes, comment), commenting on
   an issue and closing or reopening an issue. The approval card shows the repository, item, operation,
   exact outbound text, GitHub App identity, and reviewed PR head or issue state. The trusted device
   signs a short-lived single-use decision bound to the issuing node, binding revision, project,
   repository, item, expected revision, operation and text. The node verifies it under local policy,
   checks the current item before calling GitHub, and supplies the signed commit SHA when posting a
   PR review. A changed item asks for a fresh decision. GitHub may still change concurrently between
   the check and the write. A timeout after sending is recorded as an unknown outcome and reconciled
   before any new attempt. The node records intent before sending and the provider result afterwards.
   The hub projects execution status and the resulting link to users with access. Merge and branch
   changes would require their own decision.
6. **Protocol and rollout.** Add capabilities, typed commands and bounded project records as
   append-only schema changes after explicit schema approval. Ship the binding and read-only views
   first, then board distribution, then signed actions. An older client can still use the board, and a
   client with an older node shows the GitHub capability as unavailable.

## Consequences

The project stays usable while its configured machine or GitHub is offline. The most recent successful
read can be marked stale, and an action waits for the configured machine and a live, valid decision.
One machine owns the polling budget and the record of outbound actions for a binding. Repository
administrators need to install an app and grant repository access before GitHub management is available.

Implementation checks cover project-role visibility, private data isolation, stale reads and revisions,
wrong-target signatures, expiry, replay, revoked bindings, and unknown write outcomes against a fake
GitHub service. Keep the existing approval authority in [ADR-0020](0020-approval-authority.md).
See [GitHub App installation authentication](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/authenticating-as-a-github-app-installation)
and [GitHub pull request reviews](https://docs.github.com/en/rest/pulls/reviews).
