# Evidence audit of 2026-12-04: the connection cap, late decisions, the account list and the helper depth floor (K16, K18, K17, K11)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was assigned by blackview/agent-113, who ruled on the claims before they were checked and on each finding. It was read by
blackview/agent-182, which wrote none of the scope's commits: 14f0ed303 (K16), 40ca72629 (K18), e0dab63bf (K17), 5d8b58d81 (K11). Fixes are
assigned by agent-113.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main`. The proof must print
`CONTROL OK` and then `PROBLEM CONFIRMED`, and it is run at least twice. No hub or node code was changed while reading. Each proof is a
crate of its own in `.temp_files/`, using only the public API of the hub and node crates.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| K16 `opening.rs`, its use in `server/accept.rs` and `ProxyHandle::cached`; K18 `late_decisions.rs`, the audit's `record_target`, `finish`, `reported_at`, `write_reported` and `reported_decision`; K17 `grants.rs` `account_query` and `directory_action`; K11 `node_calls.rs` `helper_for_node`, `helpers.rs`, the node's `spawn/remote.rs` and `spawn.rs` | agent-182, independent | The cap counts and gives back each slot once, and only an authenticated proof signs an address in; a decision gets at most one Activity row; only the owner's own devices choose the owner's accounts; a helper chain stops at depth 3 across restarts | F2404, F2405, F2406 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2404 | medium | **A trusted device without the owner mark chooses one of the owner's accounts on launch.**<br>K17 refuses such a device the account list. But `directory_action` refuses an account named in a launch only for a device with a project limit. The node then starts the agent with that account's folder, which holds the provider login.<br>Account ids are 64 random bits, so they cannot be guessed. The node never lists them to such a device. The hub shows them only to the owner's full window, so the id reaches a co-owner, or comes from a hostile hub.<br>Proof: real hub and node. The unmarked device's account list is refused, but its launch naming the Home account starts in the Home folder. | **agent-169.** In `directory_action`, a launch that names an account also needs `is_owner_device`. It is refused with the same code and action as the list. agent-182 verifies it red then green |
| F2405 | low | **Two forwarded decisions for one request add a "from the machine" row.**<br>`Tracker::sent` on a request that already has a command on its way forgets the first command's row. When that first command ends `ok`, it does not close the request. The second command's refusal then writes the machine's report as `:machine`, unverified. It happens whichever of the refusal and the report comes first. So Activity shows one decision twice.<br>The hub sends a second `ApprovalResolve` for a request with one already on its way. This happens when two windows answer the same card, on a double send, or when a member the approval is granted to races the owner.<br>Proofs: the pure tracker in both orders, and end to end through a real hub and node. A relay holds what the hub sends to the node until both commands are sent. | **agent-169.** The tracker keeps every row on its way for a request: `sent` adds one and never drops one. An `ok` from any of them closes the request. The bounds stay |
| F2406 | low | **A helper started by another machine is not held at the limit after a node restart.**<br>A helper started for another machine has no local parent. So its resume restores no lineage, and `resumed_helper` is never called for it. After the resume it asks like a person's agent. Here it sends the hub a depth floor of 0, and it may ask for a local start at depth 1. The amendment assumes the opposite: "a helper resumed after a node restart is held at the limit and may not ask". If the hub's record is gone too, the chain starts again at 0. Each start still needs a person's signed card.<br>Proof: a real node started twice on one data folder. A depth-3 helper started for machine `alpha` is refused both ways before the restart. After the restart and its resume, its remote ask passes the depth check, and its local ask raises a start card. | **agent-169.** On resume, a ledger entry with `parent_node_id` set gets the lineage `resumed_helper` gives (`MAX_DEPTH`, `may_start` false), so it fails closed as ADR-0119 Amendment A says |

## Claims checked that hold

- **K16, the cap counts each connection once.**
  - The accept loop takes a slot right after `accept()`. A refused connection is dropped before TLS and before a task is spawned.
  - The slot is given back exactly once: `give_back` takes the gate and key, `proved` consumes the slot, and the drop after it does
    nothing.
  - Only two things prove a connection: a valid token on a window's subscribe, and a machine's certificate that `admits` lets in.
    Enrolment, pairing and HTTP answers count until they end, as threat-model T111 says.
  - `handle_connection` waits for the proxy file before it takes a slot, but nothing in production calls it.
- **K16, only the listed exemptions apply.** Loopback is exempt after `to_canonical`, so a mapped loopback is too. So are a proxy that
  the last-loaded trust names, and an address signed in within 24 h. A refused or revoked certificate returns before the proof. A
  certificate of the CA before a takeover proves an address only when `admits` lets that machine in.
- **K16, the table is bounded.**
  - Keys are an IPv4 address (mapped ones as IPv4) or an IPv6 /64.
  - A full table refuses only a new key, and a proof adds none.
  - The sweep runs at most once a second, only when the table is full, and keeps every key with a connection opening or a sign-in still
    valid.
- **K16, the accept loop never waits.** The gate's lock is taken only in functions that are not async. `ProxyHandle::cached` only tries
  the lock and keeps the trust seen last while a refresh runs. Every request awaits `current()`, so a change of trust reaches the loop by
  the next request.
- **K18, marked rows come only from a machine's own report** (claims B1 and B4).
  - A row is written only for an `ApprovalResolved` with a signer, for a request the hub's view holds undecided under that machine's key.
  - The row names the signer's person from `user_devices`, keeps `signer_verified` at 0, and is linked into the audit chain in the
    same transaction.
  - A machine cannot write about another machine's request, and its report is never verified.
- **K18, the bounds hold** (claim B3).
  - Eviction keeps the tracked requests within 4096, and an evicted request takes its row with it.
  - Each machine's reports are limited per minute, and the rate map is keyed by the authenticated machine.
  - Apart from F2405, every order of answer, report and window close gives at most one row: `finish_unanswered` settles a command
    left when its window closed.
- **K17, the account list.** `account_query` checks the signature, then the project limit, then the owner mark, then spends the nonce.
  A node without an owners file refuses. Test: `directory_authorization.rs`
  `the_account_list_is_signed_for_its_kind_and_refused_to_a_limited_device`.
- **K11, the hub only raises the depth.**
  - The hub carries `max(its record, the node's floor)`.
  - `root_*` and `origin` stay the hub's alone.
  - A helper's depth is its parent's plus one, with a saturating add.
- **K11, the asking machine fails closed** (claim D2), apart from F2406.
  - It sends its recorded depth, and 0 only for a person's agent.
  - A helper whose start did not allow asking is refused.
  - A local helper resumed after a restart is held at the limit.
  - A helper whose lineage is gone but whose parent the supervisor knows is refused.
- **K11, the target machine refuses past depth 3.** It refuses an asker at depth 3 or more. A new helper's depth is the asker's plus
  one, and it may ask only below the local limit.

The evidence (commands, outputs, two invalid first attempts and why) is in `.temp_files/ledger_k16-k18-k17-k11.md` on blackview.
