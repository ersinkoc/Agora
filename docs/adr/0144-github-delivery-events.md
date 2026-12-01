# 0144. Observe GitHub deliveries and confirm published commits
Status: Accepted
Date: 2026-12-01
Accepted: 2026-12-01 (the maintainer's own words: "ADR-0144 kabul", with its schema step, first relayed by agent-165). The build is on
the board.

## Context

The GitHub building in 3D Office can currently show the open PRs and issues that ADR-0141's
node poll observes. Polls do not establish which actor made a change or when it happened.
A machine's Git history can show a commit under its current HEAD. That observation does
not prove that GitHub received it.

## Decision

1. An operator may enable GitHub App webhook delivery for a repository already bound
   under ADR-0141. Route the HTTPS endpoint to the binding's node. Keep the webhook
   secret on that node, separate from the GitHub App private key. Require a bounded
   request body and verify GitHub's HMAC over the raw body before decoding it. Match
   the installation and numeric repository identifiers to the configured binding.
2. Start with `pull_request`, `issues` and `push`. Recognize supported actions and
   retain the provider delivery ID and a digest of the verified body so redeliveries
   do not animate again. Enqueue accepted work before acknowledging it. Persist and
   forward small typed facts through the existing node link, scoped like the tracker.
   Treat titles and comments as data. Reconcile current PR and issue lists through
   the existing poll so lost or out-of-order webhooks do not leave stale state.
3. Keep local observations separate. A local `post-commit` hook can announce that a
   commit was created when the workspace operator opts in. The existing watcher and
   log remain available for repos without hooks. A local `pre-push` runs before
   transfer and cannot confirm it. Mark a commit as published only from a matching
   GitHub push fact or a read that confirms membership in the intended remote ref.
   Carry the exact repository, full ref and object ID in that fact.
4. Any future Office control to publish a ref or open a PR needs its own signed
   action and node policy. Show the exact destination, workspace and ref or PR base
   and head, and re-check them on the node before execution. Use normal fast-forward
   rules for branch publication. GitHub deliveries and local hooks carry no authority
   to publish, start an agent, or send an approval.

The appended observation event and project result field are defined in the
[protocol specification](../specs/protocol.md#github-delivery-facts-adr-0144).
Test invalid signatures, wrong
bindings, duplicate and reordered deliveries, aborted pushes, and reconnect and
reconciliation after a missed delivery.

[Validating GitHub webhook deliveries](https://docs.github.com/en/webhooks/using-webhooks/validating-webhook-deliveries)
[GitHub webhook event types](https://docs.github.com/en/webhooks/webhook-events-and-payloads)
[Git hooks](https://git-scm.com/docs/githooks)
