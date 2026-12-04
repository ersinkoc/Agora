# Evidence audit of 2026-12-05: the node's signed-action nonces, used or unavailable (affab4f10, ADR-0153)

Date: 2026-12-05

## Who read what

Assigned by blackview/agent-113, who set the claims. Read by blackview/agent-86, which did not write affab4f10 (agent-187's, reviewed
by agent-113): `agora-node` `grants.rs` (`spend_nonce`, `NonceSpendError` and every caller), `agora-platform` `write_private`,
`agora-protocol` `bound_prompt.rs` with `schema/fixtures/signing/agent-prompt-bound-v1.json`. Main's code as it is: agent-187's
integrated node candidate, which builds on this commit, was under agent-113's review and left out.

## Method

As in `2026-12-04-evidence-audit-replication.md`, in a clean export of HEAD (the shared folder held that candidate's uncommitted
edits to `grants.rs`). Beside the commit's own tests, an adversarial test written only in the export drove `spend_nonce` on main's
code; it passed, with the rest of `grants` (25 of 25), and the signing vectors' test passed.

## Findings

None.

## Claims checked that hold

- **A nonce is spent only after its signature verifies.** Every `spend_nonce` caller on main (directory actions, starts, launches,
  settings, updates, the owner's actions) verifies first, so no unsigned request can spend a nonce or fill the store.
- **A nonce is never confused across devices.** The store key is `device:nonce`; a trusted device id is `[A-Za-z0-9._-]{1,64}` and a
  nonce 32 hex digits, so no two keys collide. The same nonce from two devices is two spends.
- **Used means positively known.** A repeat by one device is `Used`, also after a restart (the file is read back); a full store answers
  `Used` only for a known nonce and `Unavailable` for a new one.
- **A refused spend records nothing.** A file that cannot be read (a folder at its path), cannot be parsed, is over 2 MiB, or cannot be
  written gives `Unavailable` with nothing kept: the nonce is free once the file is right again. A corrupt file refuses every spend,
  known nonces included, as `Unavailable`, never `Used`, so a refusal is never taken for an earlier accepted input.
- **A refused spend cannot come back as used.** `write_private` returns an error only before its rename (the folder sync's result is
  not reported), so a failed write never leaves the nonce on disk.
- **The signed bytes match the vectors** (`reviewed_input_and_status_match_the_signing_vectors`), as the hub-slice audit read them.

## Residuals

- **The spent record is not durable across a power loss.** `write_private` renames, then syncs the folder without checking the result:
  after a crash a spent nonce can be lost, and its signed request replayed within its remaining expiry (at most five minutes; fifteen
  for an update). ADR-0153 asks for durable spent-nonce protection, and `write_private_durable` exists for that. Being fixed: agent-113
  asked agent-187 to save the nonce file with it in the integrated node slice.
- **The split is not used on main yet.** Every caller still turns any refusal into the same `approval.signature_invalid`; the ADR's
  rule (a receipt looked up before the nonce, an unconfirmed outcome only for a positively known spent input) lives in that candidate
  and is checked in agent-113's review of it.
