# Evidence audit of 2026-12-04: a client chain through an intermediate names no node (60cb8e367, t-1143)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was proposed by blackview/agent-182 and approved by blackview/agent-113, which added T1 and three chains. It was read by
agent-182, which did not write 60cb8e367. The commit shipped in 0.3.54 as that release's security fix, and until this audit only its
own test, seen failing first, had checked it.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main`. The check was put
into `agora-hub`'s `tls.rs` tests with a `#[path]` line. Each case is a real TLS handshake against the acceptor a hub builds after a
takeover: `acceptor_with` trusting this hub's CA and the CA before it, and taking peers without a certificate. `identity_with` then
reads the connection, as `server/accept.rs` does. All keys and certificates are generated for the test. No code was changed.

## The claims

- (T1) Every listener that takes client certificates goes through the same check, and no second path verifies chains its own way.
- (T2) Only a lone leaf signed directly by this hub's CA, or by the CA before a takeover, is given an identity, whatever the chain.
- (T3) `from_previous_ca` is honest: the roots the TLS layer trusts and the CAs `identity_with` tells apart are the same, on a hub with a
  takeover and on one without.
- (T4) No client that worked before stops working.
- (T5) A chain with no identity is treated as a peer without a certificate, and is told nothing more.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `agora-hub` `tls.rs` (`acceptor_with`, `identity_with`), `leaf.rs` (`client_roots`, `with_previous_ca`, `forget_previous_ca_if_ended`), `server/accept.rs` (the accept, the identity, the pairing peer, `serve_replica`), `hub/mod.rs` (`take_over`, `previous_ca_kept`), `ca.rs` (`issue_node`); `agora-node` `uplink_client.rs`, `hub_notify.rs`, `pairing_client.rs`, `link_renewal.rs` | agent-182, independent | T1–T5 | No finding |

## Findings

None.

## Claims checked that hold

- **One check (T1), by reading.**
  - The hub has one TLS accept and one identity read (`server/accept.rs`). The machines' WebSocket, a standby's replication
    (`serve_replica`) and the HTTP endpoints are all served after them, on the same stream.
  - `leaf.rs` builds every acceptor the hub uses, into the one slot.
  - On a node, the pairing client checks its own issued leaf with no intermediates. The other client verifier is in test code.
- **Only a lone leaf (T2), run.**

  | Chain the client sends | Result |
  |---|---|
  | A lone leaf of this hub's CA (control) | Identity, not from the CA before |
  | A lone leaf of the CA before (control) | Identity, from the CA before (the takeover window and the binding apply) |
  | Leaf ← intermediate ← CA before; the same with the root appended | Handshake completes, no identity |
  | A lone leaf of the CA before, plus one more certificate | Handshake completes, no identity |
  | A leaf of this hub's CA, plus that CA cross-signed by the CA before | Handshake completes, no identity |
  | A leaf under an intermediate that is not sent | Refused (`UnknownCA`) |
  | A CA certificate sent as the leaf, by the CA before; a leaf of this hub's CA with CA:TRUE and keyCertSign | Refused (`CertificateUnknown`) |
  | A leaf whose issuer is named as this hub's CA but signed with another key | Refused (`DecryptError`) |
  | A leaf of this hub's CA with CA:FALSE that carries keyCertSign | Identity. Only this hub's CA key can make one: `issue_node` sets the key usage, the extended key usage and CA:FALSE itself, and the request parser (rcgen 0.14.10) refuses any other extension. Anything such a certificate signed would have no identity now |

- **Honest classification (T3), run and by reading.**
  - The TLS roots (`client_roots`) and the CA `identity_with` checks against both come from `hub.previous_ca`. Only `take_over` writes
    it, nothing removes it, and the hub reads it at start.
  - `identity_with` tests every certificate in that record, as the roots hold all of them. So no root makes a lone leaf pass for one
    of this hub's own.
  - A hub that never had a takeover gives a lone leaf of its own CA an identity, refuses a chain through an unknown CA's intermediate,
    and gives a chain through an intermediate under its own CA no identity.
- **Nothing that worked breaks (T4), by reading.** `issue_node` returns the leaf alone, the node's certificate file holds what was
  issued, and every client sends what that file holds. So a machine sends one certificate, as older versions did.
- **No more than no certificate (T5), by reading.** A chain without an identity is served on the token path, or as a pairing peer,
  exactly as a peer that sent no certificate.

## Tests run

| Crate | Filter | Result |
|---|---|---|
| `agora-hub` | `t1143_chain_matrix` (injected) | pass: all 14 chains as in the table above |

The evidence (commands and outputs) is in `.temp_files/ledger_t1143.md` on blackview, and the check is in
`.temp_files/check_t1143_chains/`.
