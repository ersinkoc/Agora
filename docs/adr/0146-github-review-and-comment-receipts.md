# 0146. Attribute unconfirmed GitHub reviews and comments
Status: Accepted 2026-12-09 (the maintainer's explicit message: "tüm bu adr teklifleri onaylıyorum tek tek onaylıyorum")
Date: 2026-12-02
Deferred 2026-12-02 (the maintainer's answer to agent-113's question: "Ertele"); accepted as proposed 2026-12-09. The additive
negotiated capability and its schema step are approved with this acceptance. Not built; until it is, an unknown review or comment
attempt stays closed by the owner with `agora node github forget`.

## Context

[ADR-0143](0143-github-actions-need-a-signed-project-decision.md) requires the node to persist an
intent before making the approved GitHub mutation. For reviews and comments the immediate
response echoes the action's client mutation ID and gives the created item's provider ID.
If the response disappears, the documented review and comment queries give the created object
but do not expose that mutation ID. A matching timestamp, body, or author alone cannot prove
which attempt wrote it. An unconfirmed attempt currently blocks later writes to the item.
An issue close or reopen can already use the issue state and its stable item ID.

The hub currently requires the prepared input to equal the saved draft. The preview shows its
exact outbound text and the node verifies the signature over those same bytes. Giving an
attempt a persistent marker in its body therefore changes the preparation contract.

## Proposal

1. For a new PR review or issue comment, prepare a suffix containing a versioned operation
   marker derived from the action's random 128-bit ID. Append it to the saved draft before
   approval in a form supported by GitHub Markdown, for example a trailing HTML comment.
   Allow only that exact suffix as a difference from the saved draft at the hub. Show it as
   plain text in the full outbound preview and include it in the existing signature. Check
   the final body size during preparation and refuse one that will not fit. The node sends
   the signed body verbatim. Issue close and reopen keep their existing preparation.
2. Before sending, persist enough evidence to find the receipt again after a restart. Bind
   it to the action, the current App and installation, the repository and stable item ID,
   the expected operation and review commit when applicable, and a digest of the final
   outbound body. The record stays private on the binding node.
3. When asked to check an unknown outcome, use repository-scoped read credentials on the
   binding node. Accept a unique provider object only if its stable item, expected content
   and operation agree with the recorded attempt, and GitHub identifies its author as
   the bound App's bot. Confirm that attribution with a provider-verified stable identity
   before enabling this path. Store the created provider ID durably before returning
   observed. A missing candidate, ambiguous evidence, a binding mismatch or an older
   attempt without the necessary evidence keeps the outcome unknown. A read never retries
   the mutation.
4. Bound list reads and rate-limit them with the existing provider gate. Keep the existing
   checks that authorize the read. Add an append-only negotiated capability for the changed
   preparation contract. Enable the marker only when both the hub and node have agreed to
   the capability. Mixed versions keep the exact saved draft and the existing reconciliation
   behavior. Any schema step needs explicit approval before implementation.

## Verification

Exercise a lost response after a provider write, restart before the receipt check, and
a durable observed result that unblocks a new signed action. Refuse matching text from a
different actor, the wrong item or commit, two matching objects, and missing evidence for
old attempts. Verify that stripping or changing the suffix invalidates the signed decision.
Verify the exact outbound preview in both themes and with the keyboard.

[GitHub GraphQL issue mutations and types](https://docs.github.com/en/graphql/reference/issues)
[GitHub GraphQL pull request mutations and types](https://docs.github.com/en/graphql/reference/pulls)
[GitHub REST pull request review receipts](https://docs.github.com/en/rest/pulls/reviews)
