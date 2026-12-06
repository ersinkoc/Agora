# 0143. GitHub actions need a signed project decision
Status: Accepted
Date: 2026-12-01
Accepted: 2026-12-01

## Context

[ADR-0141](0141-project-github-tracking-and-approved-actions.md) establishes the repository binding,
read-only polling and investigation workflow. A decision about a GitHub item belongs to the project
and its bound machine. The window needs a wire format for the exact action the user approves, and
the machine needs to remember an attempt through a restart.

## Decision

1. **Draft.** An agent submits a typed suggestion alongside its investigation report. The board
   checks that the current task belongs to that run and that its stored GitHub source names the
   project, numeric repository id, item kind and number. The owner's window can also draft from a
   tracked item. Drafts are data for the owner to review. The binding machine prepares an action
   from the draft using its current repository identity and GitHub's current item revision. It
   writes a private prepared record with a random 128-bit action id and binding revision.
   For preparation, the machine can reuse a repository-scoped read token in memory for the
   current binding until two minutes before the provider's expiry, with a 50-minute upper
   bound. Missing expiry and authentication failure prevent reuse.
2. **Project view.** The GitHub tab shows drafts and their status. The approval dialog names the
   machine, repository, item, operation, provider revision and GitHub App identity. It shows the
   complete outbound text as plain text, including links and mentions, and indicates that mentions
   can notify people. The available operations are PR approve, PR request changes, PR review
   comment, issue comment, issue close and issue reopen. The user can also dismiss a draft.
3. **Wire.** Add a `github.actions.v1` capability. A hub-scoped list returns the authorized project's
   `ProjectGitHubAction` records. A prepare command takes a project and draft id. The hub resolves
   the bound machine and forwards preparation to it. An execute command carries the action id,
   trusted device id, expiry, nonce and detached signature. The hub forwards it to the same
   machine that prepared the record. Typed progress and outcome records carry the action id,
   project, state and provider result reference. The node stamps outcomes. The hub applies the
   same role and project scope as the draft. The schema remains append-only.
4. **Signature.** Use ES256 and the trusted device authority of [ADR-0020](0020-approval-authority.md)
   and [ADR-0028](0028-approval-signatures.md). Sign the UTF-8 domain `agora-github-action-v1` followed
   by a NUL and the canonical fields in order. Each text or byte field starts with a four-byte
   unsigned big-endian byte length. The fields are machine id, device id, 16-byte action id,
   16-byte nonce, expiry in milliseconds as unsigned 64-bit big-endian, project id, 32-byte binding
   revision, numeric repository id as unsigned 64-bit big-endian, item kind as one byte, item
   number as unsigned 32-bit big-endian, operation as one byte, expected provider revision, and
   the exact outbound UTF-8 bytes. The node verifies the signature against the stored prepared
   record, the device's current project allowance, its own policy and a live five-minute expiry.
   Before executing, the node compares the prepared record's binding revision with its current
   binding and refuses a mismatch.
5. **Attempt.** The node atomically consumes the nonce and durably records the intent before
   sending a GitHub mutation. A node restart loads prepared records and old intents before
   accepting another decision. An intent without a verified result is shown as unknown. The node
   checks the current item before it executes and includes the signed PR head SHA when creating
   a review. For issues it checks the expected state and the last edited revision. Changes can
   happen between that check and the provider write. A changed item needs a fresh proposal and
   signature. A write installation token is minted for the bound repository and needed permission
   only after the decision passes the node's checks.
6. **Reconciliation.** A lost response produces an unknown outcome wherever GitHub may have
   received the request. Use the provider's recorded review, comment or issue state to reconcile
   when it gives enough evidence. An unknown intent stays visible in the queue until resolved.
   A new attempt requires the owner to review the latest state and sign a fresh decision.

## Consequences

The existing project board can distribute an investigation independently of the action decision.
The node controls GitHub writes and holds its credentials and single-use state across restarts.
The action returns to the project view as a queued, completed, refused or unknown result.

Before shipping, add shared signature vectors and fake-provider tests for the wrong machine,
repository, project, revision, text, signing device, expiry and nonce. Exercise restart before
send, restart after send, timeouts, permission removal and two clients trying the same decision.
Check the full-text card and its keyboard path in both themes.

## Implementation notes

- **Reconciliation evidence (t-3217).** A close or reopen whose result was lost is observed when the issue's state is the one asked
  for. A comment or review whose result was lost is observed only when exactly one recent entry on the item matches it: the
  installation authored it (`viewerDidAuthor`), its body hashes to the attempt's exact outbound text (the attempt keeps that SHA-256),
  it is no older than the attempt (the issue's revision time for a comment; the attempt time less five minutes of clock skew for a
  review), a review has the same state and commit, and no other attempt has claimed it. The node reads the 50 newest entries; when
  older ones exist and those read do not reach back before the attempt, it stays unknown. Two matching entries, an entry another
  attempt claimed, or an attempt recorded before its text was hashed also stay unknown. The matched entry's id becomes the attempt's
  provider id, so the item takes new actions again. The window offers the check for every unconfirmed action. The one way
  to misattribute is another writer as the same App on the same item, after the attempt, with byte-identical text while the
  attempt itself never landed: in practice a second Agora node bound to the same repository with the same App, posting the same
  draft text.

[GitHub pull request reviews](https://docs.github.com/en/rest/pulls/reviews)
