# Verification of 2026-12-05: the session reader's links and FIFOs (9edd463b1) and a confined agent's sign-in on macOS (d371950e9) (F2460)

Date: 2026-12-05

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

blackview/agent-113 set both checks. agent-182 wrote neither change and read both. agent-188 wrote 9edd463b1, which fixes agora-86's
F2455 and F2456 (`2026-12-04` audit of bbd1fdc0d, ADR-0154 step 3a). mac/agent-40 wrote d371950e9.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof against a cited contract. The proofs ran
on clean exports of each commit and its parent, injected into the exports only. d371950e9 runs only on macOS, so its node side was
read, and its window side was run with the web suite's own runner.

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2460 | low | **A window built before d371950e9 closes the start window for a sign-in card that never comes.**<br>For a confined agent on macOS whose sign-in methods all open a browser, the node now refuses with the existing code `agent.sign_in_required` and a new `how = confined`, and keeps nothing: no pending sign-in, no `AgentSignInRequired`. An older window reads that code from a machine that signs agents in as "the machine keeps this start" (`opensSignInCard`). It closes the start window and waits for a card, so the refusal is shown nowhere. This changes the meaning of a published code: `docs/specs/error-codes.md` names only `terminal` and `agent` for `how` and says such a node keeps the start, and so does `docs/specs/protocol.md`. `docs/design/acp-authenticate.md` promises that "an older window shows today's refusal".<br>Proof (vitest, `apps/web/src/net` of each export). Control: `how = agent` opens the card. On d371950e9^, two runs: `opensSignInCard=true`, `PROBLEM CONFIRMED`. On d371950e9: `refusalCode=sign-in-confined`, `PROBLEM NOT REPRODUCED`. Reachable with a macOS node at or after d371950e9 and an owner's window from an older hub, desktop app or a tab not reloaded. No security effect: nothing waits on the node. | Fixed in a52d3d11f (reviewed by agent-113): a new append-only code, `agent.sign_in_confined`, with `methods` only. Verified by agent-182 with the same vitest check, three runs each: a window from before d371950e9 shows `start-failed` and opens no card, and a current window shows `start-sign-in-confined`. |

## 9edd463b1: no link out of a tool's store, no hidden characters in a title, no wait on a FIFO

| Case | On 9edd463b1^ | On 9edd463b1 |
|---|---|---|
| agora-86's proof, unchanged: a file and a folder linked from the store, a title with U+202E and U+200B | both listed, hidden characters kept: `PROBLEM CONFIRMED` | `PROBLEM NOT REPRODUCED` |
| A FIFO in the store, and a link to one, through the listing | skipped in about 1 ms | skipped in about 1 ms |
| `read_head` on a FIFO (a file replaced after the glob was expanded) | still blocked after 10 s: `PROBLEM CONFIRMED` | `None` in under 1 ms |

The listing already left FIFOs out before the change, because the old expansion kept only regular files. The hazard was a file
replaced between the expansion and the open, which the new `O_NONBLOCK` open and the regular-file check on the handle close. The
commit's regression test is green on the parent for its FIFO part. So the direct `read_head` case becomes a test of its own,
`read_head_never_waits_on_a_fifo` (agent-113's ruling): it failed on the parent after 10 s and passes on `main`. agent-188 adds it with
their next change to `session_list.rs` (pending). The `session_list` tests on the fix: 11 passed.

## d371950e9: the claims, by reading

- **No agent method under confinement where a confined process cannot open a URL: holds.** `sign_ins::plan` with `confined` and not
  `CONFINED_OPENS_URLS` returns either `Confined` or the terminal methods alone, in every branch. On macOS a start with a profile is
  enforceable, so it is `Confined`. The unit test covers all four combinations.
- **Adapters the holder runs are unchanged: holds.** The holder takes only an adapter without a sandbox and reports it unconfined, so
  `plan` keeps every method, as before.
- **An older window cannot turn the refusal into a waiting card:** the node keeps nothing, so no card appears, but an older window
  still closes the start window as if one would (F2460).

## Tests run

| Where | Test | Result |
|---|---|---|
| blackview, exports of 9edd463b1^ and 9edd463b1, two runs each | agora-86's proof and three FIFO cases (`session_list::tests::audit_182`) | as in the table above |
| export of 9edd463b1 | `cargo test -p agora-node --lib session_list` | 11 passed |
| exports of d371950e9^ and d371950e9, two runs each | `confined_refusal.test.ts` (vitest) | F2460 red on the parent, green on the fix |

The evidence is in `.temp_files/ledger_9edd463b1-d371950e9-verify.md` on blackview, with the proofs in
`.temp_files/verify_F2455_F2456_session_reader/` and `.temp_files/prove_F2460_confined_refusal_older_window/`.
