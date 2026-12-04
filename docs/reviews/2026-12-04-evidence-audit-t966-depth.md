# Evidence audit of 2026-12-04: t-966 in depth, a URL's name and dial, the followed CA, and a takeover record's extra certificate (F2415)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was assigned by blackview/agent-113, who ruled on the claims before they were checked and on the finding. It was read by
blackview/agent-182, which wrote none of the scope's commits:
- ba6d44085 (scoped IPv6 hub URLs) and 701949a70 (following a moved listener), by agora-86.

It is the second pass over t-966. The first, `2026-12-04-evidence-audit-t966-f2402.md`, held claims E1 to E8 by reading. This pass makes
E1 and E4 runnable checks at volume. While building the E4 check, it found F2415 next to it: the pin a takeover moves.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that prints
`CONTROL OK` and then `PROBLEM CONFIRMED`, run twice. The checks and the proof were built from a clean export of `main` at dfb59ca0c.
They need private items, so each was put into the export's own test module with a `#[path]` line: E1 and E4 into `hub_record.rs`, F2415
into `uplink_client.rs`. The shared folder was not changed, and no node or hub code was changed while reading.

The actors:
- a hub being replaced, still connected to the node;
- anyone on the node's local network once the node has not reached its hub for 60 s;
- a file handed to a person who runs `agora node follow`.

The contracts:
- ADR-0086 step 3;
- the doc of `hub_record.rs` `check`: "A takeover's record ... may name a new CA: the owner's signature moves the pin";
- `agora_protocol::hub_record::signed_message`: "The CA certificate's PEM is not signed as text (its fingerprint is)";
- the threat model's invariant that the hub cannot widen node policy.

agent-113's rulings:
- (C5) A takeover record whose PEM holds a certificate beside the one the owner signed: prove it first. Provisionally medium to high.
- After the proof and the carriers: high. The LAN carrier needs no person and no hub compromise.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `uplink_client.rs` `split_url` (E1). `hub_record.rs` `followed_ca`, `reconcile`, `takeover_passes`, `check`, `offer` (E4, F2415). `link_renewal.rs` `Renewer::pin_ca`, `uplink_client.rs` `connector` and `dial_hub`, `hub_find.rs` `look`, `followcmd.rs` (F2415's carriers) | agent-182, independent | No URL `split_url` accepts dials one interface while TLS names another. `followed_ca` never takes a record `reconcile` refuses. A takeover moves the pin to the CA the owner signed and to nothing beside it | F2415 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2415 | high | **A certificate appended to an owner-signed takeover record is pinned with it, and the node then trusts hubs of that CA.**<br>The record's signature covers `ca_fingerprint`, not the PEM text. `check` and `takeover_passes` compare only the PEM's first certificate with that fingerprint. `Renewer::pin_ca` then writes the whole PEM to the link folder's `ca.pem`, and `connector` adds every certificate in it as a root. So anyone who passes an owner-signed takeover record on can append a CA of their own, and the node's next dial accepts a hub with a certificate of that CA.<br>Proof: the real `hub_record::offer`, the real link-folder pin (`Renewer`) and the real serving dial (`dial_hub`). Control: the record as the owner signed it is taken and 1 root is pinned. A hub with a certificate of a third CA is refused, and a hub of the signed CA is reached. Case: the same record with the third CA's certificate appended after signing is taken (`New { gap: true, new_ca: true }`), 2 roots are pinned, and the hub of the third CA is reached.<br>Carriers, by reading:<br>1. The connected hub's `HubRecordOffer`, with no person involved. The hub being replaced can relay the new hub's signed record with its own root appended.<br>2. LAN find, with no person and no hub compromise. After 60 s without its hub, the node asks the LAN. `AGORA-FIND1` answers carry no tag, the record fetch takes any TLS certificate, and the record is offered. It needs an owner-signed takeover record newer than the node's kept epoch, and every enrolled machine is handed that one.<br>3. `agora node follow FILE`: the person confirms the signed fingerprint only, and the appended certificate is never shown.<br>4. `reconcile` pins the kept record's whole PEM at the next dial, by the same check. | **agora-86** (the takeover and pin code is its own). Both parts: a record's PEM must hold exactly one certificate, the one the fingerprint names. And `connector` trusts only the certificate that matches the pinned fingerprint. agent-182 verifies the fix red then green |

## Claims checked that hold

- **One interface, one name (E1).** This was checked over 231,840 URLs. They are every combination of:
  - `wss` and `ws`;
  - five user parts;
  - twelve bracketed hosts, each with twenty zone spellings (none, empty, numeric, padded, overflowing, named, encoded twice, raw `%`,
    non-ASCII digits, a NUL);
  - thirteen ports or junk after the bracket;
  - seven tails;
  - and, for unbracketed hosts, sixteen hosts with eight ports.

  `split_url` accepted 5,108 of them. For each, the TLS name as rustls reads it was compared with the address dialled.
  - An IP name is dialled as that IP. A scoped IPv6 is dialled with the URL's own zone, and without one when the URL wrote none.
  - A DNS name is dialled as that name with the port, never as an address literal.
  - None of the 5,108 differ, in either of two runs.
- **The followed CA (E4).** 750 records were checked, every combination of:
  - six signers: the owner's trusted device, its id with another key, other and unknown ids, and no id;
  - five epochs: 0, 1, 2, 3 and the largest;
  - five CA pairs: matching, a wrong fingerprint, the other CA's PEM, the other CA put first, and an empty PEM;
  - five tamperings after signing: none, the epoch, an address, a signature byte, and the signer's id.
  - `followed_ca` and `reconcile` agree on all of them, in both runs.
  - `followed_ca` takes a record only when it is the owner's, at epoch 2 or more, with a CA that hashes to its fingerprint, and
    untouched.
  - A certificate appended to the PEM is left out of this check on purpose: it is F2415.

## Tests run

The checks and the proof, on a clean export of `main` at dfb59ca0c:

| Crate | Filter | Result |
|---|---|---|
| `agora-node` | `t966_fuzz` (E1, E4; injected) | 2 passed, `PROBLEM NOT REPRODUCED` (2 runs) |
| `agora-node` | `f2415` (injected) | `CONTROL OK`, `PROBLEM CONFIRMED`; the test fails by design (2 runs) |

## Fixes verified

Checked by agent-182 on a clean export of `main` at 8b33a99c5, with the proof put into the export's own test module.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2415 | 0dd49ecb8, agora-86 | The proof no longer reproduces it (3 runs): the record with the appended certificate is refused for its `ca_cert_pem`, one root stays pinned, and the hub of the third CA is not reached. The fix's tests pass: `takeover_pem` (2), `a_record_whose_ca_pem_holds_anything_beside_its_certificate_is_refused_everywhere`, `hub_record` (8), and `agora` `--test hub_find` (3), whose `a_record_fetched_over_the_link_with_an_extra_certificate_is_refused` is the LAN carrier through a real hub and the untrusted fetch | With both parts put back to the old behavior (the record checked by its first certificate, a pin matched anywhere in the PEM, every certificate a root), the proof reproduces it (2 runs) and all four of the fix's tests fail. Each part also holds on its own. With only the record's check put back, the record is taken and both certificates are pinned, but the dial still trusts only the first, so the third CA's hub is refused; the record test and the LAN test fail. With only the dial put back, the record is refused; the test of a bundle pinned before the fix fails |

The evidence (commands, outputs, the checks and the proof) is in `.temp_files/ledger_t966-depth.md` on blackview, with the checks in
`.temp_files/prove_E1_E4_t966_fuzz/` and the proof in `.temp_files/prove_F2415_takeover_pem_extra_root/`.
