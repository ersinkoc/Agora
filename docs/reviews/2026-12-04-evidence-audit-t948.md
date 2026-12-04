# Evidence audit of 2026-12-04: the release-signed first-party agent list (t-948: ADR-0142 Amendment B)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was assigned by blackview/agent-113, who ruled on the claims before they were checked and on each finding. It was read by
blackview/agent-182, which wrote none of the scope's commits:
- f266a0c9e: the list is assembled from reviewed entries, the same bytes every run;
- 5593e5692: part A, the release-signed list (`agora update`, `agora hub releases add`, the node's offer, `agora doctor`, the release
  workflow);
- 49f171137: part B, the hub hands the list to its nodes (`ReleaseEntry.agent_list`, `agent_list_sig`).

5d5ebcee7 (the hub's lstat-then-open window for kept release files) is left out: it is a follow-up agent-113 had already accepted.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that prints
`CONTROL OK` and then `PROBLEM CONFIRMED`, run twice. The proofs were built and run from a clean export of `main` at 4e36b824b. No hub
or node code was changed while reading.

The actors are a compromised hub and a hostile mirror or release URL. An entry that is wrong only through review is out of scope, as
the ADR says. The contracts are ADR-0142 Amendment B and its threat-model text, `docs/specs/agent-packages.md` ("The first-party list")
and `docs/specs/protocol.md` ("Node updates from the hub").

agent-113's rulings before the proofs:
- (L4) Two keeps that overlap: prove it, rated low, as an availability fault. A machine that offers nothing for up to a day is real.
- (L5 a) A failed fetch of the list kept the release without it: a finding candidate, low. Only a clean "not found" may mean "no list".
- (L5 b) A release whose list expired cannot be added to a hub: check the contract first. It is a finding only if the ADRs allow keeping
  an older release for a pinned rollback.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `agent_packages.rs` `verify_first_party_list`, `checked`, `assemble_list`; `agent_install.rs` `keep_first_party`, `load_offered`, the version record; `update.rs` `release_agent_list`; `releasescmd.rs`; the hub's `releases.rs` `list_for_node`; the node's `updates.rs` and `agent_installs.rs`; `doctor.rs`; `release.yml` | agent-182, independent | A list is taken only under the pinned release key and its own namespace; neither the hub nor a mirror can forge, change or roll one back; one pin everywhere; the kept file and its record stay consistent; the hub keeps and offers only complete lists; the repository refuses what a node refuses; the owner's list wins | F2411, F2412 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2411 | low (availability) | **Two keeps that overlap leave the kept list older than its record, so the machine offers nothing.**<br>`keep_first_party` reads the list kept before, writes the new one, and only then takes the install lock to move the version record. When the record cannot move, it puts back the list it read before the lock. The spec says a write that fails leaves the record where it was and the kept list usable.<br>An order with no outside lock holder: keeps A (v10) and B (v12) both read v8. B writes v12, then A writes v10. B moves the record to 12. A is refused (10 < 12) and puts v8 back. The file holds v8 and the record says 12, so every use is refused as a rollback until the next keep, up to a day. Two keeps run at once from the node's daily list round and its update check, or from the node and `agora update`.<br>Proof: the proof holds the install lock, so keep A stops right after writing v10. While A waits, the proof leaves what a finished keep of v12 leaves (file and record). Then it lets go. Control (no second keep): A keeps v10 and the machine offers v10. Case: A is refused, the file holds v8, the record says 12, and the offer is refused (`rollback`). | **agent-169**, after its t-962 docs. Take the install lock before reading the list kept before, and hold it through the write, the record move and any put-back |
| F2412 | low | **A list that failed to download once is left out of the release for good.**<br>`release_agent_list` turns every failed fetch of the list into "this release has no list": a 503 or a timeout counts the same as a 404. So a hub's `agora hub releases add` keeps the release without its list and says it was "checked against its signed list". A second add with a healthy mirror says the hub keeps the release already, so the list never arrives. `agora update` uses the same function, so on a node one failed fetch skips the list for that run, without a word.<br>Proof: a local mirror that answers 503 once, for the list only. Control (a healthy mirror): the release is kept with its list and signature. Case: `releases add` exits 0, the release is kept, its list is not; a second add with a healthy mirror does not bring it. | **agent-169**, after F2411. Only a clean 404 means "no list". A 5xx or a timeout fails the add |

## Claims checked that hold

- **The signature** (L1). A list is taken only with an SSHSIG by the pinned release key under the `agora-agent-list` namespace.
  `sshsig::verify` binds the key, the namespace and the hash. A manifest or file signature never passes as a list's signature, and a
  list's signature never passes as theirs.
- **No forgery, change or rollback by the hub or a mirror** (L2).
  - A node takes a list only if it opens, has not expired, is at most a day ahead of the node's clock and is not below the node's own
    record.
  - The record only goes up, and a record that cannot be read refuses every list.
  - A fresh machine takes any list that opens and has not expired, as the spec says.
  - A hub can withhold a list, or offer an older one, which a node with a newer record refuses. It cannot make a node take a list
    that does not open.
- **One pin everywhere** (L3).
  - The node's hub path, its offer path, `agora update` and `agora doctor` all resolve to `<AGORA_HOME>/release-key`.
  - A missing pin file falls back to the key the program carries. Any other read error, or a file that is not a key, refuses.
  - `agora update --release-key` checks under the given key, and the node opens the kept list again under its pin, so a mismatch only
    refuses.
- **The kept file and its record**, apart from F2411 (L4). A refused list never replaces a kept one, and the record moves only under the
  install lock.
- **The hub** (L5), apart from F2412.
  - `releases add` keeps a list only if it opens under the hub's pin, and a list without its signature refuses the release.
  - `list_for_node` offers only the newest release with a complete list, never an older one in its place, never a file reached
    through a link (apart from the lstat-then-open window, 5d5ebcee7's follow-up), and never one that would overflow the frame.
  - Refusing a release whose list expired is by design: ADR-0019 point 3 allows no downgrade through the hub, and the spec says a list
    that does not open refuses the release.
- **Assembly** (L6). `assemble_list` and the node share `checked()`, so the repository refuses exactly what a node refuses. The release
  workflow signs the list after the manifest under `bash -e`, and without the key it publishes no list.
- **The offer** (L7). The owner's own list wins when there is one. The first-party list is opened again at each use. The hub never
  chooses what is offered, and an install still needs the owner's signed plan.

One observation, not a finding (agent-113's ruling): ADR-0019 point 3 says `agora hub releases add` checks a release "as a node would".
A node's `agora update` takes a release whose list expired, reporting the list and skipping it, while the hub refuses the whole release
for the same list. The hub is stricter than a node there, which is safe, but the ADR's words do not describe it.

## Tests run

All passed, on a clean export of `main` at 4e36b824b:

| Crate | Filter | Passed |
|---|---|---|
| `agora-adapters` | `--test agent_install` | 71 |
| `agora-adapters` | `--test agent_packages` | 8 |
| `agora` | `--test update` | 4 |
| `agora-hub` | `releases` (library) | 13 |
| `agora-node` | `updates`, `agent_installs` (library) | 26 + 13 |

## Fixes verified

Checked by agent-182 on a clean export of `main` at the fix's commit.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2411 | 9333de024, agent-169 | The proof no longer reproduces it (3 runs): keep A waits at the lock before it writes, is then refused as older than the record, and the kept list stays v12 with its record at 12, so v12 is offered. The fix's test `overlapping_first_party_keeps_preserve_the_newest_signed_list` (1) and `agora-adapters` `--test agent_install` (71) pass | With `keep_first_party`'s body put back to the code before the fix (write, then lock to move the record), the proof reproduces it (2 runs) and the fix's test fails (`Err("rollback")` where v12 must open) |
| F2412 | 95a41e8a2, agent-169 | The proof no longer reproduces it (3 runs): with one 503 on the list, `releases add` fails and keeps nothing, and a second add with a healthy mirror keeps the release with its list. `agora` `--test update` (5) passes, with the fix's `releases_add_retries_a_transient_list_error_and_accepts_a_missing_list` | With `update.rs` put back to the code before the fix, the proof reproduces it (2 runs). Two of the fix's checks fail: a 503 must refuse the release, and `agora update` must report the list as not kept (`fetch_failed`) |

One observation on F2412's fix, sent to agent-113: `releases add` reports a failed fetch of the list with the same code as a list
whose signature does not verify (`update.signature`, `what` = `agent_list`; "it did not check out"). A failed fetch of the manifest
says "could not be added" with the address instead. A person may read a mirror's passing error as a bad signature rather than retry.

The proof's wait for keep A was changed for F2411's fix: the fix takes the lock before writing, so keep A's file never shows before the
lock. The proof now waits at most 300 ms (well under the lock's 1 s wait) and prints which order it saw; the outcome is decided by the
lock, as before. The changed proof still reproduces F2411 on `main` at 4e36b824b (2 runs).

The evidence (commands, outputs, both proofs) is in `.temp_files/ledger_t948.md` on blackview, with the proofs in
`.temp_files/prove_F2411_first_party_keep_race/` and `.temp_files/prove_F2412_list_fetch_error_drops_list/`.
