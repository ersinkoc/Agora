# 0028. Approval signatures: ECDSA P-256
Status: Accepted
Date: 2026-11-07
Accepted: 2026-11-07 (maintainer's explicit approval in chat)

## Context
ADR-0020 requires user-signed approvals verified on the node; ADR-0015 left open where the browser holds the signing key.
`agora-node::approvals` has a `Verifier` trait but no scheme.

## Decision
- Approval decisions are signed with **ECDSA over P-256 with SHA-256** (ES256), the algorithm WebAuthn, WebCrypto and
  secure enclaves (iOS, Android, TPM) all support.
- The signed message is `agora-approval-v1 NUL node_id NUL approval_id NUL verdict` (`approvals::signed_message`).
- Signature encoding on the wire: fixed 64 bytes (r || s). Public keys: uncompressed SEC1 point (65 bytes).
- Trusted device keys reach a node only through a user-signed change (ADR-0020); until then the node trusts none and denies.
- Whether the browser key is a WebAuthn credential or a non-extractable WebCrypto key stays a client decision; both produce ES256.

## Consequences
One verification routine on the node covers browser, desktop and mobile. Ed25519 stays the scheme for registry signatures (ADR-0018).

## Amendment A. A single decision binds the words the person read

Status: Accepted (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K8)
Date: 2026-12-03

Proposed by agent-86 with agent-113's agreement, from the t-832 approvals audit. The maintainer decides; nothing is built before.

**The gap.** A single (ONCE or unset) decision on an agent's request is signed over `agora-approval-v1 NUL node_id NUL approval_id NUL
verdict`. The node acts only on its own record of the request (looked up by the 128-bit id it made), so a hub cannot change what runs.
But nothing the person signs names what they read: a compromised hub can relay the card with other words (`action`, `detail`) to the
signer, and the person approves "read README.md" while the agent asked to run something else. The start, skip and always decisions do
not have this gap: their domains (`agora-approval-start-v1`..`v4`, `agora-approval-skip-v1`, `agora-approval-always-v1`) bind the
hash of the request's `detail` or the request itself. This is the one decision whose words a hub can change unnoticed, against ADR-0020's
"the hub only relays" in spirit.

**What changes.**
1. A new domain for a single decision: `agora-approval-v2`, one NUL, then `F(node_id) F(approval_id) F(verdict) F(action)
   F(sha256(detail))` with ADR-0090 Amendment A's framing (`F(x)` = the decimal byte length of `x`, `:`, `x`), the verdict `0`/`1` and the
   hash in lowercase hex. The node computes it from its own record of the request (never from anything the decision carries), as for
   the start messages. Shared vectors in `schema/fixtures/signing/approval-v2.json`.
2. The node says which it takes: `ApprovalRequested` gets a new field (append-only, ADR-0006) `signed_detail` (bool): true when the node
   verifies `agora-approval-v2` for this request. A signer that knows the field signs v2 when it is set and v1 otherwise. The node takes
   v2, and v1 as long as its policy allows it (3). `ApprovalSnapshot` carries the same flag (`signed_detail`, field 9), relayed by the hub
   as the node said it, so a window that loads its requests from a snapshot knows it too (agent-113's review of the build).
3. A node policy line `approvals.signed_detail = required` (the owner's, on the machine; the hub cannot set it): the node then refuses a
   v1 single decision (`approval.signature_required`, a new error code with `domain`). Without the line it takes both, so signers from
   before keep working. A hub that drops `signed_detail` on its way to a signer cannot make such a node take a v1 answer: the line, not
   the field, decides. A later ADR may make `required` the default once the clients that sign ship v2.
4. Clients: the terminal client and `agora approve` sign v2 when the field is set. The web window and the desktop app too, though their
   key sits in a page the hub serves (T55), so for them this changes nothing against a compromised hub.

**Threat-model effect.** T1 and T60 gain: with `approvals.signed_detail = required`, a single decision signed by a key the hub's code
cannot reach (the terminal client's, the CLI's) binds the action and detail the signer was shown, so a hub that rewrites a card makes the
signature fail on the node and the request stays waiting. Without the line, or for a key in a hub-served page (T55), nothing changes.

**Cost.** One schema field, one error code, one policy line, one signing domain on the node and in two signers, and their vectors.
Nothing changes for a node or signer that does not use it.

