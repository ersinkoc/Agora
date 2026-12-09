# Evidence audit: the GitHub path on a node (t-5261)

Date: 2026-12-09. Baseline: `6620cd2f8` (`delivery.rs` unchanged through `3a024307e`). Roadmap: M1.5, review debt. Machine: blackview,
Linux. Finding IDs F2580–F2589 were reserved; F2580 was used. Round 2 (base `fd4b82cdd`) used none.

**Result: one fix, Medium (round 1). Round 2 found no defect and holds one candidate it could not prove.**
- **F2580:** the journal of GitHub action attempts filled up by bytes before it made room by count. From then on every action failed
  with an internal error. The same root could record an action that was sent as unknown.

## Scope and method

- **Read:** `crates/agora-node/src/github/`: the webhook and its receipt journal, the poll and the GitHub client, the prepared actions,
  and their delivery. Read only, for context: the hub's drafts, the prepare route, and the task a GitHub item opens.
- **Evidence:** a fake provider at the delivery code's own seam. There was no network and no real GitHub token. The proofs ran as
  temporary tests in an export, never in the shared folder. They are kept in the ignored `.temp_files/` on blackview
  (`ledger_t5261-github.md`, `t5261/`).

## F2580: the attempt journal refused by bytes before it made room (Medium)

- **The contract:** `prune` says "the journal never fills up for good" (F1). Once it is full, the oldest delivered attempts make
  room. A journal full of unknown outcomes is refused with the named `node.resource_limit`.
- **What happened:**
  - `prune` counted attempts (`MAX_ATTEMPTS`, 1024), but the file is read and written whole under `MAX_FILE` (512 KiB). With ids of a
    realistic length, about 600 bytes an attempt, the byte bound comes first.
  - The proof sends attempts the way `execute_with` does after its checks. The 853rd attempt was refused with
    `internal(github.action_attempts)`, at 524217 bytes, and so was every one after it. The provider was never called.
  - Its control, 100 attempts, went through. The proof was run twice, with `PROBLEM CONFIRMED` both times.
- **Who reaches it:** the owner, by ordinary use: about 850 actions within the 30 days a delivered attempt is kept, fewer with long
  project or device ids. After that, the node's GitHub actions fail until attempts age out, or until the journal is removed by hand.
- **The same root, a second edge:** `send_once` writes the intent, then the provider's id, which makes the record longer. If the intent
  fits by a few bytes but the id does not, the second write fails. The action stays recorded as unknown, though GitHub has it, and
  later actions on the same item are refused as `unknown_previous_attempt`.
- **The fix (`delivery.rs`):**
  - `prune` also makes room by bytes. The oldest delivered attempts go while the journal would not take one more attempt at its
    largest size (`ATTEMPT_MAX_BYTES`, from its fields' bounds where they enter). Each unknown attempt is counted with room for the
    provider id it may still get (`PROVIDER_ID_MAX_BYTES`).
  - An unknown outcome is still never dropped.
  - A journal full of unknown outcomes is refused with `node.resource_limit` before anything is asked of GitHub. Its `limit` is
    `MAX_ATTEMPTS`, or the number held when the journal is full by bytes.
- **Tests:**
  - Two tests failed on the baseline and pass with the fix:
    - `a_journal_full_by_bytes_makes_room_for_the_next_attempt` (an internal error);
    - `a_delivered_attempt_is_kept_as_delivered_when_the_intent_fit_by_a_few_bytes` (it gave `Unknown` where `Completed` was due).
  - `the_largest_attempt_fits_the_room_the_journal_keeps` checks the bound.
  - `a_journal_full_of_unknown_outcomes_is_full_before_max_attempts` checks the refusal and its limit.
- **Verified:**
  - The proof, unchanged, says `PROBLEM NOT REPRODUCED`: 840 kept, 516173 bytes.
  - The verifier passed 3 runs out of 3, each sending 3072 actions with 512-byte project ids and one in 40 left unknown. Every write
    fit `MAX_FILE`, and no unknown outcome was dropped.

## Held, not changed (no proof)

- A webhook delivery replayed after the receipt journal's 30-day window. A replay needs GitHub's signature over that exact body.
- Characters that do not show, in the owner's own drafts. The approval dialog shows them.
- The task a GitHub item opens holds only `repo#N` and its address, so it carries no text from the item.
- A private key file with loose permissions is a warning in `agora doctor`, not a refusal. This is documented behaviour.
- Comments arriving faster than a check reads them can keep an unknown attempt unknown. `agora node github forget` is the owner's
  way out.

## Round 2: report, tokens, remote URLs and the webhook check (base `fd4b82cdd`)

This round read the paths below; nothing was run, since no candidate needed a proof lane. Each line names what was checked
and why it holds.

- **`task_report_github`, who may post where.**
  - The node sends the report only with the caller's live run, and only for a project on the hub's board (`replies.rs`).
  - The hub (`github_drafts.rs`, `github_investigation_draft`) takes it only from a running, not forgotten agent on that node whose
    run matches. The task must be the caller's, not done, and claimed since that run.
  - The item comes from the hub's own record of the investigation (`github.investigation.source.<project>/<task>`), never from the
    report. Its repository must be the project's current binding.
  - An agent therefore cannot aim a draft at another project, repository or item. The draft stays a draft until the owner signs it.
- **The draft and the completion.** The draft is stored in the same transaction as the task's completion (`boards.rs`,
  `settings.extend(draft)` before `store_board`). A refused completion stores none.
  - A report sent again, after a lost response, finds the task done and is refused.
  - An identical draft is never queued twice (`add_draft`).
  - Hidden characters in the summary or text are refused.
- **Tokens stay on the node.**
  - The installation token is used only in the `Authorization` header (`github.rs`, `Http::request`).
  - `Installation` is neither serialized nor `Debug`.
  - `PollError` carries no text, and the GitHub log lines are fixed codes.
  - The client is HTTPS only, with no proxy and no redirects. A redirect could otherwise carry the header elsewhere.
  - An agent's environment is an allow-list, and `GITHUB_TOKEN` is among the names its test keeps out (`agora-adapters` `inheritable`).
  - The existing poll test checks that the state sent on contains no token.
- **Secret files.**
  - The webhook secret is closed to other users, read without following a link as a small regular file, and refused when shorter
    than 32 bytes.
  - The App key is read without following a link; its mode is round 1's held line.
- **A remote URL with credentials (G008).**
  - `normalize_remote` drops the user information (everything before the last `@` of the authority), the query and the fragment, so
    neither reaches a project id.
  - The node reads the URL with `git remote get-url origin`.
  - What G008 still leaves open is a scrub of old ids, a decision for the owner and not a defect.
- **The webhook signature and framing.**
  - HMAC-SHA-256 is checked over the raw body before JSON is parsed, with `ring`'s constant-time `hmac::verify`.
  - The App comes from the path, and the body's repository and installation must match exactly one binding for that App.
  - A header given twice, `Transfer-Encoding`, `Content-Encoding`, a length that is not digits and bytes beyond the length are refused.
  - t-5216 already probed the Host and length checks over a live loopback socket (`2026-12-09-evidence-audit-hub-http.md`), so they
    were not probed again.
  - Slow bodies are held by the threat model's own line: a buffering proxy in front.

### Held, not changed (no proof)

- **A lost comment matched to an old one whose attempt was pruned.**
  - Check on GitHub takes a comment written no earlier than the issue's `updatedAt` at preparation (inclusive, as ADR-0143 says). It
    skips comments that attempts still in the journal hold.
  - A delivered attempt leaves the journal after 30 days, or sooner for room (F2580), and its comment is then held by no one.
  - Suppose a new attempt has byte-identical text, its response was lost, and it never landed. On an item quiet since the old
    comment, the new attempt would be shown as delivered with the old comment's id.
  - It needs GitHub to set the issue's `updatedAt` equal to that comment's `createdAt`. Without the real service that cannot be
    checked, so it is a follow-up with both possible fixes, not a finding.
