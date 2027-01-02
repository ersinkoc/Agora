# Pairing: find a hub, compare a number, connected (ADR-0065, rung a)

Status: built in steps (section 10); sections 12, 13 and 14 say what each step decided. The rest of this document is the design it was built from. ADR-0065 is accepted; this document is the protocol it asks for, written before the code
so that the part that decides who may join (a new way to authenticate) is read on its own. Rung (b), the typed number with a PAKE, is not here.

## 1. What it replaces
Today a machine joins with the hub's CA file, a one-time code and a long command (ADR-0015, `crates/agora-hub/src/enroll.rs`): the node
dials `wss://` trusting only the CA it was handed, sends `EnrollRequest { code, node_id, csr_pem }` and gets a certificate. Pairing removes the
two things a person has to carry between machines (the CA file and the code) and asks the owner for one decision on the hub, once, with a number
to compare. The join string and the code stay as the fallback.

## 2. The hub's switch: "open for pairing"
- Closed by default. `agora pair open` (and "Add a machine" in the window) opens it for **10 minutes**; `agora pair close` and the timeout close
  it; `agora pair status` says which. Opening and closing are owner-only and audited.
- While closed: no discovery answer (the hub is invisible), and every pairing message is refused with `pair.closed`.
- Closing ends every pending pairing session at once.
- **The switch is for machines.** A browser asking to sign in (section 6) does not need it open, is not ended when it closes or times
  out, and its approval closes nothing and ends no machine request; a machine's approval ends no browser request. Browser requests have
  their own bounds (section 6). (Amendment of 2026-12-15, ADR-0067 Amendment A5.1: a phone that scans the QR code must be able to ask
  without the owner first opening "Add a machine".)
- **One machine per opening.** An approval closes the switch too, whoever gives it (an owner window, `agora pair open`): the hub does it when
  it takes the approval, so the approved machine still gets its certificate and every other request still waiting ends as closed (not a
  failure for anyone; its machine gets `pair.closed`). A refused approval (`pair.state`, `name_in_use`) closes nothing. The `pair.approve` audit
  row is the record of that closing (#942).

## 3. Finding a hub (UDP)
- A fixed UDP port (`DISCOVERY_PORT`, one constant, chosen at implementation), `std::net` only, no new dependency.
- Request: the 12 bytes `AGORA-DISCO1`, then 16 random bytes, **padded to 128 bytes**. A request shorter than 128 bytes or with another prefix is
  ignored: the reply is never larger than the request, so the hub cannot be used to amplify traffic at a spoofed address.
- Reply, sent unicast to the sender only: a protobuf `HubAnnouncement { name, port, ca_fingerprint, accepts_pairing: true, version }`
  (`ca_fingerprint` = SHA-256 of the CA certificate's DER). Replies are rate limited: 10 a second for the whole hub (every reply counts),
  and 3 **searches** per 10 seconds per source address. A search is one set of 16 random bytes: its copies from the same source inside
  that window (the query sent to both broadcast addresses, and the finder's repeats) are not counted again and are answered again at
  most once a second, so a lost reply is made good and a search made again at once is still answered. The finder sends its one query
  again every half second for its whole wait (another hub may answer later), and lists each hub once.
- An announcement is a **candidate**, never a trust anchor: nothing is shared with the hub because it answered. The fingerprint is shown to the person
  next to the hub's name and is public information. (A rogue responder can only get itself listed; it still cannot pass section 5.)

## 4. Messages (new, append-only; defined in `schema/agora/v1/pairing.proto`, field numbers and carriage in docs/specs/protocol.md "Pairing")
Machine to hub, on a `wss://` connection, in this order: `PairRequest`, `PairReveal`. Hub to machine: `PairChallenge`, `PairResult`.
Owner to hub (from an owner window): `PairApprove { pair_id }`, `PairDeny { pair_id }`, `PairOpen`, `PairClose`, `PairStatus`.
Hub to windows: `PairRequested { pair_id, kind (machine|browser), name, os, address, number, expires_ms }` and `PairDecided { pair_id, outcome }`.
New error codes: `pair.closed`, `pair.limit`, `pair.expired`, `pair.mismatch`, `pair.denied`, `pair.unknown`, `pair.state` (a message that is not allowed in
the session's current state, section 5a), `pair.insecure_transport` (a browser request over a transport that cannot carry the session safely, section 6)
(stable codes with parameters; the sentences live in `locales/`). `pair.names_missing` (the hub cannot name its addresses in its certificate, section 15) is sent in answer to `PairOpen`. One more is machine-local, never sent: `pair.name_unverified` (section 5, step 6b).

## 5. The handshake for a machine
Connection: the machine does **not** know the hub's CA yet. It dials the hub's TLS with a verifier that accepts a leaf certificate it cannot chain
to anything, and records `leaf_hash = SHA-256(leaf DER)` as the machine saw it. This connection carries the pairing messages and nothing else; the
verifier is used for pairing only, never for the node link, and is a separate type so no other code can pick it up by accident.

The verifier relaxes **one** check, trust in the issuer, and nothing else:
- It still verifies the TLS 1.3 handshake signature (`CertificateVerify`) against the leaf's public key with the crypto provider's own signature
  check (proof that the peer holds the key of the leaf it presented). It must never return an unconditional "valid" for the signature, and a
  missing or empty leaf, a failed or unsupported signature, or a handshake that does not complete is a refusal. Without this a party that merely
  replays a leaf it saw could pass as that hub.
- Pairing connections are **TLS 1.3 only** (so no extended-master-secret question and no renegotiation), with a fresh connection per pairing.
- The verifier cannot be constructed by the node-link or any other path, and the connection is closed after one pairing (section 7).
- **Session binding.** Immediately after the handshake, and before any pairing message, each side reads `exporter` = the TLS exporter
  (`export_keying_material`, rustls, no new dependency) with label `EXPORTER-agora-pair-v1`, an empty context and length 32 (the construction of
  RFC 9266, with our own label). The hub reads it from its side of the same connection. It is frozen for the session and then used in step 4.

1. **Commit.** The machine makes `nonce_n` (16 fresh random bytes from the system CSPRNG, never reused) and its keypair and CSR, and sends
   `PairRequest { commitment, node_name, os, version }` with
   `commitment = SHA-256("agora/pair/v1/commit" || nonce_n || csr_hash)`, where `csr_hash = SHA-256(CSR DER)`.
   The hub checks it is open and the limits (section 7) **before allocating any state**, makes `pair_id` (128 random bits) and `nonce_h` (16 fresh
   random bytes). The session now owns its tuple (section 5a).
2. **Challenge.** The hub replies `PairChallenge { pair_id, nonce_h }`.
3. **Reveal.** The machine sends `PairReveal { pair_id, nonce_n, csr_pem }`. The hub recomputes the commitment from `nonce_n` and the CSR it
   received; a different value ends the session (`pair.mismatch`, counted as a failure). The CSR is parsed and the proposed node id checked by
   the same rules as enrolment today.
4. **The number.** Both sides compute the same short number from what each of them saw:
   `sas = HKDF-SHA256(salt = "agora/pair/v1", ikm = exporter || leaf_hash || csr_hash || nonce_n || nonce_h, info = "sas")`, first 8 bytes as a
   big-endian integer, mod 10^6, shown as `482-193` (the bias of 2^64 mod 10^6 is below 10^-13). The hub's `leaf_hash` is its own certificate's and
   its `exporter` is read from its side of the connection; the machine's are what its verifier recorded and what its side of the connection derived.
   The machine displays "Approve on the hub. Number 482-193". The hub sends `PairRequested` (with the same number, the node's name and os,
   and the address the connection came from) to every owner window and every notifier (ADR-0051).
5. **Approve.** The owner compares the numbers and presses Approve (or Deny). Only an owner session may; the pairing must still be pending and
   inside its time limit (5 minutes from the reveal). Approve and Deny are **terminal and one-shot**: the first one moves the session out of
   `Pending`, the hub issues at most one certificate per session, and it does so for the frozen tuple (section 5a), never for values taken from
   a later message. On approval the hub issues the certificate with the existing `Ca::issue_node` for the node
   id (a name that already belongs to another machine is refused unless the owner explicitly says "replace", exactly as re-enrolment works today)
   and sends `PairResult { approved, cert_pem, ca_pem }` on the same connection, then closes it.
6. **The machine checks before it keeps anything.** (a) the certificate it got is for its own key and node id; (b) the leaf it saw in step 1
   chains to `ca_pem` (verified with the certificate library, with `ca_pem` as the only root, after the handshake signature was verified during the connection) and the address or name it dialled is one of that leaf's names (section 5b says how the hub's leaf gets that name; the
   check is never skipped, and a failure is the machine-local `pair.name_unverified`, the machine says so and stores nothing; the name half
   needs no CA, so it is also checked as soon as the handshake ends, before step 1, and a leaf that does not name the dialled address ends
   the pairing there: no request, no number, no card for the owner, nothing issued, so the hub keeps no name for it (#901)); (c) only then does
   it store the CA and its certificate in its link folder, as `agora node enroll` does today. A mismatch is thrown away and nothing is stored.
   `agora node enroll` (and `agora up`'s own enrollment) checks its answer the same way before it keeps it (t-832 F2300,
   `uplink_client::check_enroll_answer`): the answer's CA is exactly the one pinned for the connection, and the certificate chains to it,
   is valid (a start up to 24 h ahead is taken, ADR-0085 Amendment A), is for client authentication, names the node id and holds its
   own request's key; otherwise nothing is written and the command says which check failed (`cli-enroll-answer-invalid`, CLI text only,
   no error code).
7. **Device trust in the same step** (ADR-0065 decision 5, ADR-0061): the machine then asks, on the machine, once, "Trust the owner's devices on
   this machine? [y/N]" with each device's fingerprint, reusing `agora node trust --from-hub`. It is the node's own question; the hub cannot
   answer it.

### 5a. Session state: what is frozen and what may happen once
A session is `Awaiting-reveal -> Pending -> Approved | Denied | Expired | Closed`, owned by **one connection**.
- At the commit the hub freezes, per session: the owning connection, `exporter`, `leaf_hash`, `commitment`, the node's source address and
  `deadline`; at the reveal it adds `nonce_n`, `csr_hash` and the proposed node id. None of these changes afterwards.
- `pair_id` is a lookup key and **not a bearer capability**: a message naming a `pair_id` is honoured only on the connection that owns it. Another
  connection naming it gets `pair.unknown`, gains nothing, and counts as a failure for its own address.
- A second `PairRequest`, a second `PairChallenge`, a second or replayed `PairReveal`, or a reveal out of order is `pair.state`: it ends the
  session (not a retry), counts as a failure and never replaces or edits the stored tuple.
- Approve and Deny are terminal. A reconnecting machine cannot reclaim a session: it starts a new one (new nonces, new limits check). A result is
  sent once, on the owning connection; if that connection is gone the approval is void and no certificate is issued.
- Every retry is a fresh session with fresh nonces; no nonce, commitment or exporter is ever accepted twice (the hub keeps the commitments of the
  last 10 minutes to refuse a repeat).

### 5b. The hub's certificate names (the default LAN install)
Today `hub_run` issues the hub leaf with the name `localhost` unless `--name` is given, so a hub reached by its LAN address could never pass
step 6b, and the later node link (which verifies the name against the CA it pinned) would fail for the same reason. Two ways to fix it:
- **Provision the names (recommended).** When the hub starts and again at every `agora pair open`, it takes the names it is reachable at: the
  `--name` values, `localhost`, its host name, and the IP addresses of the interfaces it listens on (for a wildcard listen address, each
  non-loopback address of its interfaces, through `agora-platform` since enumerating them is OS-specific). If that set is not covered by the
  current leaf it issues a new leaf from the **same CA** (so the CA fingerprint and the nodes already enrolled do not change) and the listener
  switches to it for new connections. Discovery announces only addresses that are in the leaf. Failure mode: if the interfaces cannot be listed
  or issuing fails, `agora pair open` fails with an error saying which names are missing and suggests `--name`; it never opens with a leaf that
  cannot match. An address that appears later (a DHCP change) is picked up at the next `pair open`; until then a machine dialling it gets
  `pair.name_unverified`, visibly, with nothing stored.
- **Pin the approved CA instead.** After the number comparison, accept the leaf by `ca_fingerprint` / `leaf_hash` without a name match. The
  number already authenticates the leaf, so this is not weaker for the pairing itself. It is **not recommended**: the node link afterwards
  verifies the hub's name against the pinned CA (that is what keeps a stolen-CA-less impostor out), so either that check would have to be
  relaxed for every later connection, or the machine would pair and then never connect.

Decision recorded here: **provisioning**; pinning is rejected as above (the maintainer may overrule: it would need a rule for the node link, which
is an ADR-0015/0062 matter and not decided here). Acceptance cases: a default hub (no `--name`) paired from a second machine by its LAN IP and by
its host name completes and the node link then connects; the same hub dialled at an address that is in no name fails closed with
`pair.name_unverified`; a leaf from another CA with the right name fails (wrong CA); the right CA with a leaf for another name fails (wrong leaf).

**Built:** provisioning, as chosen above, is section 15.

### Why this resists a machine in the middle
A party in the middle terminates the machine's TLS with its own certificate `C_m` and relays to the hub over a second connection. The machine's
`leaf_hash` is then `H(C_m)` and the hub's is `H(C_hub)`, and the two TLS sessions have different exporters: the two numbers differ except by
chance. (The party cannot present the hub's real leaf either: the handshake signature would need the hub's key.) The attacker sees the machine's *commitment*
before it chooses anything toward the machine, and the machine's nonce and CSR are revealed only after the attacker has fixed its own nonce toward
the machine, so it cannot grind a collision after the fact: it has one attempt for each pairing, about a 1 in 10^6 chance **per attempt**. A failed attempt shows up as two
different numbers on two screens, the owner presses Deny, and it counts as a failure (section 7). The hub is the owner's own machine, so the hub's
nonce needs no commitment. This is a reasoned argument, not a formal proof; a reviewer found no offline grinding break when nonces are fresh and a
session is one-shot, and the design depends on exactly those two rules (5a).

**Aggregate bound.** 10^-6 is the figure for one constrained comparison, not for a window. The budget that turns it into a bound: every failure
(mismatch, a Deny, an expiry nobody answered, an abort after the challenge, an invalid transition) counts; **5 failures hub-wide while the switch is
open close the switch** (`pair.closed` until the owner opens it again), and from one address 5 failures lock that address out for a minute
(section 7). Up to four sessions can wait at once, and a failure only counts when it ends, so one open window can put at most about 9 cards in front of the
owner (the 5 failures that close it, plus up to 4 waiting at that moment): the chance that a party in the middle gets a matching number in a
window is at most about 9 x 10^-6, **under 10^-5**, and each failed attempt is a card the owner saw. (An earlier draft said 6 x 10^-6; it did
not count the sessions that wait at the same time.) A connection that was never admitted (a first message that is a reveal) counts against its own
address only, never against the window's 5, so a host cannot close the owner's window by sending such messages (section 12).

## 6. A browser signing in
- A browser has no key and no TLS binding it can read, so the number here is **not** a handshake: the hub makes a random 6-digit number, shows it
  on the sign-in page ("Waiting for the owner to approve. Number 731-004") and on the owner's card ("Browser 'Chrome on Mac' (192.168.1.50) wants
  to sign in. Number 731-004"). Its only job is to let the owner tell two requests apart and to know it is the one they mean. It is a locator, never
  a password, and nothing is authenticated by it.
- **The poll token is the capability.** The hub makes it with the system CSPRNG, at least **256 bits**, and returns it **once**, in the response that
  creates the request, together with the number. The page keeps it in memory only (not in a URL, not in `localStorage`, not in a log, never in
  the card) and sends it in a request header on each poll. The hub stores only its SHA-256 and compares in constant time. It lives as long as the
  request (3 minutes at most). Approval alone leaves the token usable until the deadline. The first terminal poll answer consumes
  it. After denial or expiry it can only retrieve the outcome while the record is kept. Cancellation and hub restart discard it.
  Pairing for a browser is only
  accepted over TLS or from loopback (`pair.insecure_transport` otherwise), because the session is returned to the poll that proves the token.
  The hub's front listener is TLS for every non-loopback peer, and a reverse proxy that ends TLS (`tailscale serve`, a tunnel) reaches it from
  loopback, so this check has nothing to refuse in `agora-hub` and is not coded there; an embedder that serves the routes over plain HTTP on
  a non-loopback address must refuse them itself.
- **Only the token's holder continues or ends a request.** A request is polled, cancelled or replaced by presenting its token; the address is never
  a credential. A new request without a token from an address whose quota is full is **refused** (`pair.limit`); it does not touch the pending one. So a
  stranger behind the same address (a shared office or home NAT) cannot invalidate the legitimate request. "Replace" means the holder cancels and
  asks again, and that is an admission like any other (the rates below), and it does not raise a new notice while a cooldown is running.
- **Bounds (normative for browsers, as for machines; section 7).** At most **3** pending browser requests for the whole hub and **1** per address
  (amended 2026-12-15, was 4 and 2: the owner reads each card, so fewer slots to fill is the safer default), each
  lives **3 minutes**. Creating requests is limited **per address key** (exact address for IPv4, the /64 for IPv6) to **3 a minute and 20 in 10
  minutes**, and for the whole hub to **10 a minute and 60 in 10 minutes**, counted when a request is **attempted**, before anything is allocated or
  anyone is notified. Polling is limited to one poll per 2 seconds per token, 60 a minute per address key and 300 a minute for the hub; a poll over
  the rate gets `pair.limit` and does not extend anything.
- **Notices are coalesced.** The pending requests are state the owner's windows read as one list (each card shown once). A push
  notification (ADR-0051) for a request (a machine's, and a browser's once that path is built) is sent at most **once a minute for the hub**;
  requests that arrive during the cooldown are counted into the next one ("3 requests to join your Agora arrived"), and window updates are batched to at most one a second. The trace "one
  legitimate request, then 10,000 attempts to replace it from the same address" therefore produces: the legitimate request still pending, at
  most 3 admissions a minute from that address (the rest refused before any state), and at most one notice a minute, not 10,001.
- Accepted: a flood from many addresses can fill the 3 browser slots (bounded by the rates above) and make a real request get `pair.limit` for up to
  3 minutes; it cannot cancel or replace anyone's request, cannot produce more than one notice a minute, and is visible to the owner, who can deny the pending requests. Browser sign-in works only for an owner who is signed in somewhere to approve it; a hub with no signed-in window shows "ask the owner".
- On approval the hub makes a session for the polling browser: the poll that presents the token receives the session **once**, and the token is
  void from then. Anything else about sessions is as today (ADR-0049, #450). **The session is a bearer token, not a cookie** (amended 2026-12-15,
  ADR-0067 Amendment A5.1: the window has kept a bearer since ADR-0049): it is sent in the response header `x-agora-session` of that one poll,
  never in the body (so `BrowserPairState` is unchanged), with `Cache-Control: no-store`, and it is made at that poll, not at the approval,
  so an approval nobody collects leaves no session.
- Signing in a stranger by approving the wrong card is the one risk this cannot remove: the card names the browser and the address, and approving is
  the owner's decision, never the hub's.

## 7. Limits
These apply to **every kind** of request (machine and browser) and are checked before the hub allocates a session or sends a notice.
- Pending sessions: machines at most **4**, browsers at most **3** (1 per address key; section 6); from one address key at most **3 requests a minute**
  and **20 in 10 minutes**, and for the whole hub at most **10 a minute** and **60 in 10 minutes**, each kind counted on its own. A refused
  attempt counts as an attempt.
- A session lives **5 minutes** from the reveal (a browser request 3 minutes); a reveal must arrive within **30 seconds** of the challenge.
- **Failures** (commitment mismatch, a Deny, an expiry nobody answered, an abort after the challenge, a message in the wrong state, a `pair_id` not
  owned by the connection) are counted per address key: **5 failures lock that address key out for a minute**. Hub-wide, **5 failures while the
  switch is open close the switch** (the aggregate bound of section 5). These are **new keyed counters** (`PairLimits` in `agora-hub`): a map from
  `(kind, address key)` to sliding-window counts and a lockout time, plus one hub-wide counter, bounded to **1024 keys** and **10 minutes** of
  retention. A full table refuses new keys (fails closed, never evicts a live key to make room), so filling it cannot reset anyone's counters.
- They are **separate from fallback enrolment**. The existing `enroll::Lockout` is one `(count, until)` for the whole hub with no address in
  its interface, so reusing it would either not limit per address or let pairing noise lock out `agora node enroll` for everyone. It is left
  unchanged; pairing failures never touch it and its failures never touch pairing.
- One connection carries one pairing; the hub closes it after the result and after 30 seconds without a message.
- The state of every session is memory only and ends with its session, with the switch closing, or with the hub restarting. Nothing about a
  pairing is stored except the audit trail and, on approval, the certificate record enrolment already keeps.

## 8. Audit and what is never logged
Audited: the switch opened and closed (by whom); a request (name, os, address); approve or deny (the owner's device); the certificate issued (serial).
Never logged: nonces, the commitment, the exporter, the number, the CSR, the poll token or the session cookie. Limit refusals are counted and audited as a rate (kind, address key, count a minute), not one line per attempt, and at most 64 addresses of each kind are named a minute (the others are one row, `pair:*`), so a flood cannot fill the log.

## 9. Threat-model rows
The rows are in `docs/security/threat-model.md`: **T30** (a machine or browser asks to join without the owner meaning it; was T-PAIR-1), **T31** (a
party in the middle, or a second connection naming a `pair_id`; was T-PAIR-2), **T32** (a pairing secret leaks: the number, nonces, commitment,
exporter or CSR; new) and **T33** (the hub's certificate does not name the address dialled; was T-PAIR-4, honest about what is not solved yet).
The discovery row (was T-PAIR-3: a closed hub is silent, a request must be as large as the reply, replies are rate limited and unicast) is **T34**; the
re-issue of the hub's leaf while it runs is **T35**. A browser signing in by approval (section 16) is **T149**.

## 10. Order of work (each its own pull request, each security-reviewed)
1. The messages, error codes and golden fixtures (append-only), and this document updated with the ids. (Done: schema only, capability `pairing.v1`.)
2. The pairing core in the hub, pure and unit-tested (states, limits, SAS, commitment), audit; the owner's commands, `PairRequested` and `PairDecided` to owner windows, the machine handshake over the hub's TLS and the certificate at approval. (Done: `agora-hub` `pairing.rs` and `pairing_net.rs`; section 12 lists what was decided.)
3. `agora pair open|close|status`, provisioning the leaf's names (section 5b), the push notice (ADR-0051) and the browser path (section 6) on the hub.
   (Done in part: `agora pair open|close|status` and the machine's client, section 13, provisioning the leaf's names, section 15, and the push
   notice (M7.5: the hub's notifier sends what `Pairing::take_push` says is due, section 14). The browser path is not.)
4. The discovery responder (hub) and the finder, `agora join`, with the trust question (node). (Built: provisioning the leaf's names, the responder and the finder, section 15;
   the trust question too: `agora join` shows the hub's fingerprint and asks whether it matches what `agora pair open` shows, `docs/getting-started.md`.)
5. The window cards wired in (web #610 and TUI #611 already have the layout), then the browser sign-in by approval (section 6). (Built: the cards
   in the web window and the terminal client, section 14; the browser sign-in by approval is not.)

## 11. Decisions taken after the first review, and what is still open
- **Exporter and leaf both.** `leaf_hash` binds the endpoint certificate; the exporter (TLS 1.3, RFC 9266 style, 32 bytes, label
  `EXPORTER-agora-pair-v1`) binds the TLS session. Both go into the number. Cost: the pairing connection is TLS 1.3 only and the node's client
  stack must expose `export_keying_material` (rustls does; no new crate). Gain: the number depends on the TLS session, not only on the endpoint
  certificate. The reviewer found no break in the hash alone; this is chosen as the stronger and cheap option, and can be dropped to the hash if a client stack cannot expose the exporter (then that stack cannot pair).
- **Provision the leaf's names, do not pin** (section 5b). Open for the maintainer only if pinning is wanted instead: it would change the node link
  rule (ADR-0015/0062), which this document does not decide.
- **The verifier accepts an unchained leaf but not a bad signature** (section 5). The alternative, a hub certificate recognised by the discovered
  `ca_fingerprint`, adds nothing: a rogue responder can announce any fingerprint.
- **Open: the numbers** (3 a minute, 20 in 10 minutes per address key; 10 and 60 for the hub; 5 failures per window) are proposals for the
  reviewer. No ADR-0065 decision is changed: it asks for a bounded, owner-approved exchange; these are its bounds written out.

## Tests this design requires (before the code is integrated)
Machine: a party in the middle with its own certificate gets different numbers; a replayed leaf without its key fails the handshake signature; a
TLS 1.2 or empty-certificate server is refused; a second `PairRequest`, a second or replayed `PairReveal`, a reveal before the challenge, and a
reveal with another `nonce_n` or CSR are `pair.state`/`pair.mismatch` and change nothing; another connection naming the `pair_id` gets `pair.unknown`
and no authority; approve twice and approve-after-deny issue one certificate at most, none for a changed tuple; a reconnect cannot reclaim an
approval; the numbers use the exporter (two sessions with the same leaf and nonces differ); default hub (no `--name`) paired by LAN IP and by host
name succeeds and then connects; an address in no name, a leaf of another CA and a leaf for another name each fail with nothing stored; the aggregate
budget closes the switch at the 5th failure.
Browser: a stranger behind the same address cannot cancel, replace or poll the legitimate request (the legitimate token still works); a 10,000-request
churn from one address stays within the admission rates, leaves the legitimate request pending and produces at most one notice a minute; many
addresses fill at most 4 slots and no more; a token is single-use for the cookie, void after deny, cancel, expiry, close and restart, never appears in
a URL or a log, and a plain-HTTP non-loopback request is `pair.insecure_transport`; pairing failures do not lock `agora node enroll`, and its failures
do not lock pairing; a full counter table refuses new keys without resetting the others.

## 12. The hub core, as built (choices the design left open)
Built in `crates/agora-hub/src/pairing.rs` (the state machine, pure, every method takes the time) and `pairing_net.rs` (connections and the CA).
What this document did not say, and what the code does:
- **Who may pair.** A hub offers pairing (`pairing.v1`) once `hub.pairing().enable(leaf_hash)` was called with the SHA-256 of its own certificate's
  DER (`hub_run` does it); until then every pairing message is `protocol.capability_missing`. The leaf hash a session freezes is the one set at that
  moment, so a leaf that is swapped (section 5b, not built) must be set at the same time as the listener switches.
- **`node_name` is the node id.** It is checked at the reveal by the rules enrolment uses (`ca::valid_node_id`), and at the request only for size
  (1 to 64 bytes, no control characters; `os` and `version` the same).
- **An approval closes the switch** (section 2, #942): `Pairing::approve` ends every other session that is still waiting for its reveal or for the
  owner (`PairDecided` `closed` for the ones with a card, not counted as failures) and sets the switch closed, but leaves every approved
  session alone (this one, and one from an earlier opening that its connection has not collected yet), unlike `close`, which also voids an
  approval nobody collected. The window's later `PairStatus` says closed; discovery stops within half a second as for any closing.
- **Results.** A deny is `PairResult { approved: false }` with empty fields (the schema says so); an expiry is `pair.expired`; the switch closing
  is `pair.closed`. `pair.denied` is not sent by the hub core (the browser path may use it).
- **Errors for the wrong order.** A second request on a connection is `pair.state` naming the session's state (`awaiting_reveal` before
  the reveal, `pending` while the owner decides); a second reveal or any other message while waiting is `pair.state` naming the state.
  A reveal after the session ended is answered with how it ended (`pair.expired` or `pair.closed`); another message that arrives just as
  the session ends can instead get `pair.state` naming `expired` or `closed`. A first message that is a reveal (a connection naming a
  session it cannot own) is `pair.unknown`, and a repeated commitment, exporter or nonce is `pair.mismatch`; each ends the session and counts as a failure.
- **Approving a taken name.** If the node id belongs to an enrolled machine and `replace` is false, Approve is refused with `pair.state`
  (`state = name_in_use`) and the request stays pending, so the owner can approve again with `replace`. The same check runs again inside the
  issuing transaction. `replace` revokes the old certificates, as enrolling again does. The same refusal applies while another request for that node id is
  already approved and not yet issued (or being issued), with or without `replace`: only one of them could get the certificate, so the
  second stays pending until the first connection has ended.
- **Idle.** Before the reveal the 30-second rules apply. While a request waits for the owner, the connection is held for the session's 5 minutes
  and answers pings; a machine need not send anything (the 30-second silence rule would cut a request the owner has not seen yet).
- **How windows receive cards.** Two new frame kinds on the events stream, sent only to owner sessions: `PAIR_REQUESTED` (5) carrying `PairRequested`
  and `PAIR_DECIDED` (6) carrying `PairDecided`. A window gets the cards waiting when it subscribes, then each change, batched to at most one push
  a second. Memory only: never an event, never stored, the number never logged. Older clients ignore frame kinds they do not know.
- **Audit.** `pair.open`, `pair.close`, `pair.approve`, `pair.deny` (who is the owner's user), `pair.request` and `pair.issued` (who is
  `pair:<address>`, node the machine's name, outcome `ok`, a stable code, or the certificate serial) and `pair.refused` (a rate: count since the
  last report, once a minute). The number, nonces, commitment, exporter and CSR are never written.
- **The number's function** lives in `agora_hub::pairing::sas` with a test vector computed outside the code; the node side will move it to a shared
  crate or reimplement it against the same vector.
- **Which failures close the switch.** Only failures of an admitted session (mismatch, deny, expiry, abort, wrong order) count for the window's 5.
  A connection whose first message is a reveal was never admitted and has no session: it is `pair.unknown`, counts for its own address's
  lockout only, and cannot close the window. The admission counters count an attempt first against its own address and only an attempt that
  passed it against the hub's share, so one host that hammers cannot use up everyone's share (it gets `pair.limit` from its own counter).
- **Clock.** Every deadline (10-minute window, 5-minute session, 30-second reveal) runs on a clock that only goes forward (`Instant` from the
  start of the process); the wall clock is used only to show a time to a window and in the audit trail, so setting it back cannot keep a
  window or a request open.
- **Text on the card.** `node_name` must already be a valid node id at the request (so no audit row, card or counter holds anything else);
  `os` and `version` are at most 64 bytes with no control character and none of the bidirectional controls, zero-width characters or the byte
  order mark (U+200B to U+200F, U+202A to U+202E, U+2066 to U+2069, U+FEFF).
- **Not in this step:** the push notice itself (`Pairing::take_push` decides when, nothing sends it), provisioning the leaf's names, discovery,
  `agora pair`, the node's verifier, and the browser path.
- **Follow-up (needs a schema addition, so not done here):** the card does not say that the node name already belongs to an enrolled machine; the
  owner learns it from a refused approval (`pair.state`, `name_in_use`). A `name_in_use` field on `PairRequested` would let a window warn before
  anyone ticks Replace, which revokes a real machine and installs the requester.

## 13. The CLI and the machine's side, as built (choices the design left open)
Built in `crates/agora-node/src/pairing_client.rs` (the machine's protocol and checks), `crates/agora/src/joincmd.rs` (`agora join`), `paircmd.rs` (`agora pair`)
and `frontdoor.rs` (choice 3). Tests: `crates/agora/tests/pair_node.rs` (the client against a real hub listener, every refusal path) and `pair_cli.rs` (real processes).
- **The client is a state machine plus a connection.** `Exchange` (no sockets, no clock, no randomness) builds the commitment, validates the challenge (16-byte
  `pair_id` and `nonce_h`), computes the number and takes the answer once; any message out of order ends the session (`Unexpected`). `pair()` is the connection around it.
  The number function is reimplemented on this side with `ring` and checked against the same vector as the hub's (`497259`).
- **The verifier.** `UnchainedLeaf` is private to the module: it records the leaf, refuses an empty one, refuses TLS 1.2 signatures and verifies the TLS 1.3
  handshake signature with the provider's own check (a peer that cannot sign with the leaf's key fails: tested with a certificate and another key's signature).
  The configuration offers TLS 1.3 only; a hub that only speaks TLS 1.2 is refused with a sentence of its own, nothing stored.
- **What is checked before anything is kept (step 6).** The delivered CA is exactly one certificate (a bundle is refused: what is pinned is the one CA the hub's
  leaf chain used) that is a CA with the signing usage and valid now. The leaf chains to it and the dialled host is one of its leaf's names, else `pair.name_unverified`. The delivered certificate chains to that CA (client-auth verifier), is valid now, starts no more than the 10-minute clock allowance ahead of the machine's clock and lasts at most 366 days, has the client-authentication usage and is
  not a CA, its common name is the node id, and its public key is the one in this machine's own CSR. Each check has a test against a certificate wrong in just that way
  (`pairing_client.rs`, `check_delivery`), and each test was seen to fail with its check removed. The CA's fingerprint is printed in the same format as
  `agora hub fingerprint`. The module stores nothing; `agora join` stores only what `pair()` returned.
- **The name is checked twice: first before anything is sent** (#901, real-machine run RM-07). Right after the handshake, before `PairRequest`, the machine
  checks that the dialled host is one of the leaf's names (`pairing_client::leaf_names`: rustls' own name check, the one the final check runs, without the chain,
  which needs the CA delivered at the end). A leaf that fails it is `pair.name_unverified` at once and the connection is closed: no number is shown, the owner gets
  no card, the hub opens no session and issues no certificate, so it keeps no name a later join would have to replace. Before this the owner could approve, the
  hub issued and recorded the certificate, and the machine then threw it away, leaving a name the hub refused without "replace" although no machine had joined.
  Passing the early check proves nothing about the hub: the whole of step 6 still runs after the approval. Tested over real TLS in `pair_node.rs`
  (`an_address_that_is_in_no_name_of_the_hubs_leaf_fails_before_the_owner_is_asked_and_leaves_no_name`) and in `pairing_client.rs`. What is not solved: a join
  thrown away **after** the approval for another reason (the leaf does not chain to the delivered CA, a delivered certificate that fails its checks, a
  confirmed CA fingerprint that differs, the machine stopped or could not store) still leaves the certificate the hub recorded, and the owner's next join of that
  name must choose Replace. The hub cannot tell that the machine threw it away: `PairResult` is the last message and nothing answers it. Releasing such a name
  needs either a new message from the machine (a schema change) or a rule for certificates that never connected (a decision on section 12's taken-name rule),
  so it is left to an ADR.
- **A leaf that does not chain to the delivered CA is reported as `pair.name_unverified`** too (step 6b lists both under that code), with the address as the
  parameter. The sentence tells the person to ask the owner to start the hub with `--name ADDRESS`.
- **The address.** `host`, `host:port`, `[v6]:port` or `wss://host:port`; the default port is 7443 (the front door's). The host is both what is dialled and the name
  checked; for an IP number the leaf must carry that IP (a hub with only `localhost` fails closed, as the acceptance cases say). The hub address is stored as
  `wss://<what was dialled>` in `link/url`.
- **Storing** is `hubcli::HeldLink::store`, shared with `agora node enroll`: the same files, every one through `write_private` (a temporary file made new and renamed over the target, so a planted link is replaced, not followed, and a stop never leaves half a file). `node-id` is removed first and written last, so a
  stop at any point (tested with an injected failure between every pair of writes) leaves a folder that does not look joined, also when joining again with `--replace`. Every save holds the folder's guard (`link/lock`, an OS file lock opened with `open_lock_private`), so two saves that overlap (two `agora` runs enrolling at once, a `--replace` beside them) never mix one's key with the other's certificate (audit F1000). Whoever decides from `node-id` decides under that same guard: `agora join` looks again after the owner approved and stores in one step, so a link another save completed meanwhile is seen and kept (audit F1032); every enrollment with a code (`agora`'s first one with its own hub, and `agora node enroll`) holds the guard from its look through the hub's answer to the end of its save, so two of them ask the hub and save in the same order and the certificate saved last is the one the hub kept (audit F1030 and its Codex review). A join cannot hold the guard while the owner decides, so after approval it keeps a link of the same hub under the same name whose certificate ends no earlier than the one just delivered, also with `--replace`: the hub revoked the delivered one when it issued that newer one (certificates issued within the same second are not told apart: the one in the folder is kept, and the join says it cannot tell which one the hub kept and exits 1: whether the hub replaces a name in use is the owner's choice when approving). A waiter waits as long as a working holder can hold the guard (the enrollment deadlines: 25 s for the connection, 15 s for the answer, and a 10 s margin), then fails changing nothing. The node reads the five files under the guard too, through the folder it holds, so it never starts with one link's id and another's key (audit F1031); no folder is no link, and a folder that is there but cannot be resolved or entered (a link to an unmounted volume, no permission) is an error; where the guard cannot be had at all (a read-only folder) it reads at once without it, and where another command held it past the whole wait it reads nothing and ends, to be started again by its supervisor. `agora join` on a machine that already has a link refuses (exit 2) unless `--replace`. When the machine has no `machine.toml`
  it writes the settings of a node-only machine, so plain `agora` starts the node; an existing one is never touched.
- **The number is shown once.** `join` prints one line on standard output (`Number 482-193. Approve this machine on the hub...`) as soon as the reveal is sent.
  `Number`'s `Debug` prints `Number(..)`; the nonces and the exchange have no `Debug`. A test greps the captured output and every file of the machine (and the node's
  logs) after the flow: the number is in that one line and nowhere else.
- **Timeouts.** Connect and handshake 10 s each; the challenge 15 s, and the same 15 s for the answer to the WebSocket upgrade (a peer that completes the handshake and then says nothing ends the pairing in time, audit F1440); the owner's decision 5 minutes 30 seconds (the hub's session is 5 minutes from the reveal).
- **`agora pair open` is the owner's screen at a terminal (the window's cards are section 14), and only a person at a terminal can answer it.** It opens the switch (the
  hub's 10 minutes; `--minutes N` with N from 1 to 10 makes this command close it earlier, which only works while the command runs, because `PairOpen` carries no
  duration and the schema is append-only), stays in the foreground, and for each machine card prints the name, system, address and number and asks `y/N`.
  **The answer is read from the terminal only** (`agora_platform::read_confirmation`): when stdin is not a terminal the command refuses to start (exit 2, "needs you at a
  terminal", nothing opened), so a pipe, a file or a script (`yes | agora pair open`, a loop of `echo y`) can never approve. On a terminal, what was typed, held or sent before the
  question is discarded when the read starts (`tcflush` on Unix, `FlushConsoleInputBuffer` on Windows), a first key that arrives sooner than 700 ms after that is ignored (three
  such tries, then the request is denied), the line is at most 256 bytes, and nothing is echoed. Only `y` (or the locale's yes word) then Enter approves; any other line,
  including an empty one, denies. A taken name (`pair.state`, `name_in_use`) asks once more whether to replace. After one approval the hub has closed the switch itself
  ("one machine per opening", section 2): the command asks `PairStatus`, says the hub is closed again and exits, sending no `PairClose` at all. It never closes an
  opening that is not its own: it keeps the `closes_at_ms` its `PairOpen` was answered with (each opening has its own deadline), and only a
  hub that still shows **that** opening open after an approval, which only a hub from before #942 does, is closed with `PairClose` (the legacy
  fallback; reading the status and closing are two commands, so on such an old hub an opening made between them would be closed too: a known
  limit). An opening a window made meanwhile (the owner approved there and opened a new round while this command fell behind) is left open
  and the screen says so; a status that cannot be read closes nothing and says to run `agora pair status`. The `--minutes` deadline closes
  only this command's own opening by the same rule (Codex review of #1042); when the terminal goes away it leaves the switch open for its time and exits. **An owner's window
  may answer first** (#942): while it asks, the command keeps reading the hub's notices (`agora_platform::read_confirmation_until`, the same
  terminal-only discipline, read straight from the terminal and checked every 50 ms), and when the request it asks about ends anywhere else the
  question ends, nothing typed counts, and it says how: approved in a window (then it says the hub is closed again and exits, as after its own
  approval), denied in a window, or ended (ran out, the machine stopped, the hub closed), after which it waits for the next machine. The replace
  question ends the same way. **A question that comes without a keystroke** (the one before ended elsewhere, so the owner may have been typing an
  answer to it) is set apart: a separator line ("The last request ended without your answer here. A different machine is asking now...") comes
  before its card, which names the machine and its number, and an answer counts only from **2 seconds** after the question (`NEXT_THINK`,
  instead of 700 ms). A key sooner than that is thrown away with everything typed before it, said once ("That key came before you could read
  the new request..."), and the question and its wait start again, as often as it happens: it never counts toward the three tries, so a burst
  meant for the last request can neither approve nor deny this one. The ordinary first question keeps the 700 ms and three-try rules; an answer
  typed here makes the next question ordinary again. Tested in `pair_cli.rs` (a `y` typed as the window denies the first machine and 1.2 s
  after the next question, twice, approves nothing; a `y` after the wait approves it). Ctrl+C leaves the switch open for the rest of its time (run `agora pair close`).
  Browser cards are ignored here: they wait for a window. The owner's windows (section 14) answer without this command.
- **How `agora pair` reaches the hub.** The switch and the cards are memory of the running hub, so these commands connect to it as the owner with the client token in
  `<hub dir>/token` (the same path as `agora tui` on the hub's machine) over the TLS the hub already serves; `agora_tui::client::Session` now keeps the
  `PAIR_REQUESTED` and `PAIR_DECIDED` frames it receives (at most 64) for `take_pair_notes`, and exposes `command_info` (the error parameters).
- **The owner's devices in the same step (M7.5, ADR-0065 decision 5, built later):** an approved `PairResult` carries the registered
  devices (`devices`, field 4, the same list and rule as `EnrollResponse.devices`, ADR-0061), and `agora join` offers them right after the
  join exactly as `agora node enroll` does (`trustcli::offer`: each with its fingerprint, asked once on this terminal; from a script the
  ready `agora node trust --from-hub --yes --fingerprint ...` command is printed and nothing is trusted; `--yes --fingerprint FP` trusts
  exactly those; other people's devices only with `--include-others`). `--yes` without a fingerprint is refused before the hub is asked.
  `--replace` means the link here and never replaces a device's key. The machine looks at `devices` only in an approved result, whatever a
  denied or empty one carries. The front door's join (choice 3) offers them the same way. Also not built here: the browser path.
  (Provisioning the certificate's names and discovery were built next: section 15.)

## 14. The owner's cards in the web window and the terminal client, as built (choices the design left open)
Web: `apps/web/src/net/pairing.ts` (pure: the notices, the state, the rules), `usePairing.ts` (the connection), `components/PairRequest.tsx` (the card),
`Pairing.tsx` (the window switch and the recent lines). Terminal: `crates/agora-tui/src/pair.rs` and `p` in `agora tui`. Tests: `pairing.test.ts`,
`pairingCards.test.tsx`, `pair.rs`, and `crates/agora/tests/pair_window.rs` (a real hub, the real `agora join`, an owner window using the owner commands).
- **Memory only.** Cards live in client state (React state, `Book` in the terminal client). Nothing is written to `localStorage`, `sessionStorage`, a file or a log,
  and the number is never in the page title or a notification (the title count and the notifications read approvals only; tests render everything with storage and
  console spied on).
- **Direct-listener hint.** `GET /api/sessions` adds optional `loopbackOnly: boolean` for an authenticated owner session when the
  server knows its actual bound listener. The value comes from that listener's IP (IPv4, IPv6 and mapped IPv4 loopback included).
  Other roles receive their usual sessions without this field. The owner's new-machine controls show a direct-connection hint only
  for `true`; an older hub or an unknown value keeps it absent. Public proxy names and remote access can still reach a hub whose
  direct listener is local-only, so the hint describes direct connections specifically.
- **Who may see a card.** The hub sends the notices to owner sessions only; a client also does not trust that. It asks `PairStatus` once its link is live (and every
  20 seconds in the web window, which also keeps the switch's time current): `ok` means the session is the owner's, `auth.forbidden` means it is not (what was held is dropped
  and later notices are ignored), `protocol.capability_missing` means this hub does not offer pairing. Cards are shown only after `ok`.
- **Reconnect.** Every new connection starts with a `reset` (the web) or `Book::reset` (the terminal client): the hub sends the cards waiting at subscribe, so a card
  that is not sent again is stale and gone. A hub that restarted has none.
- **Where the card is.** A request is a "needs you" item: a row in the fleet console's list (it counts in the header strip and the status bar) with one button, Review.
  The row never has Approve and never shows the number. The full card is in the right-hand Needs you list (on a phone, at the top of the list), and Review brings it into
  view. Away from Home, the first card floats over the window, and then the "needs you" card opens nothing for it and the card that
  asks to confirm the hub's address waits, so one dialog at a time takes the clicks (that card waits only while a request is on screen as a dialog: floating, or the "needs you" card or its Review open; one put off with Later does not hold it back). On a hub with no machine yet the row is above the empty state.
- **Two presses to approve.** The first press (labelled **Numbers match…** since the My machines redesign) asks "Do the numbers match exactly?" or, when a fingerprint is shown, "Do the numbers and fingerprints match exactly?" Only "Yes, they match" sends it. Deny is one press. The question has a place of its own, so the buttons do not move when it appears, and the yes is disabled for 500 ms (`MIN_THINK_MS`) after it appears, so a double-click on Approve cannot reach it. `pairClicks.test.tsx` presses the real buttons in a DOM (mutations of each rule fail it). Replace is shown only after the
  hub answered `pair.state name_in_use` to an approval (the frame has no field for it, see section 12), starts unticked, and choosing it starts the two presses again.
  While the link is down, or the hub's expiry has passed, both buttons are disabled with the reason. The countdown is the frame's `expires_ms` against the window's clock.
- **Peer text.** Name, system and address are stripped of control, bidirectional and zero-width characters when the notice is read (`peerText`), shown isolated (`bdi`), and a name placed inside a sentence goes between Unicode isolates, because the web formats messages without Fluent's isolation.
- **Name, system and address** have a row each; the name and the system are isolated with `bdi` and the address is left-to-right; the number is two groups of three in large type.
- **Open the window.** On a fresh hub's empty state the owner can press "Allow a new machine to join" (`PairOpen`: 10 minutes), sees the time left, and can Close it (`PairClose`).
  A `PairDecided` `approved`, for any request and from wherever it was approved, shows the switch closed at once (the hub closed it, section 2), instead of at the next 20-second `PairStatus`.
- **Terminal client.** `agora tui` reads `p`: the first request as a card (name, system and address in rows, the number in two groups). `a` then `y` approves; any other key after
  `a` goes back; `d` denies; `r` chooses Replace on a taken name; Esc leaves it for later; nothing is sent once the request has run out or a command found the link gone. Keys typed before the card was shown are discarded, and a key sooner than 500 ms after it is
  shown is not an answer (the same rule as `agora pair open`). The footer says a machine wants to join, and counts it in "need you".
- **The push notice (M7.5, ADR-0065 decision 1).** The hub's notifier (`agora-hub` `notifier.rs`) asks the pairing state every 2 seconds for
  what is due (`Pairing::take_push`: at most one notice a minute for the whole hub, the requests that arrived meanwhile counted into it, each
  once) and sends it to the owner's targets (`<hub dir>/notify`, ntfy or webhook) at high priority, whether or not a window is open:
  "A request to join your Agora arrived. Open Agora and compare the number before you answer it." ("N requests … arrived"), with the hub's
  page (`<public-url>/#/machines`) when its address is known. It carries a count and that link only: never the number (for the owner's
  window alone, T32), the address or the name a request gave (anyone on the network can type one; a push provider is a third party).
  It does not follow quiet hours or "only when I am not looking", on purpose: the owner has just opened the switch, which closes by
  itself within minutes, and a request nobody answers in time is lost.
- **Trusting the owner's device from a card** (ADR-0067 Amendment A5.2) is built: section 16, "Allow and trust in one press".

## 16. A browser signing in, as built (ADR-0067 Amendment A5.1, t-6757)
`Pairing::browser_request`, `browser_poll`, `browser_cancel` and `approve_as` (`pairing.rs`), `pairing_net::browser_pair` and the three routes in
`web.rs`; the session is made by `HubSessions::pair_browser` (`signin.rs`). Tests: `pairing::browser_tests`, `signin::tests::browser_pair`,
`web::tests::the_browser_pairing_routes_...`, `pairing_net::tests::only_the_owner_decides_a_browser...`.
- **Routes** (JSON; every answer `Cache-Control: no-store`): `POST /api/pair/browser` with `{"name": "Chrome on Mac"}` answers
  `{"pairId": "<32 hex>", "number": "731004", "pollToken": "<64 hex>", "expiresMs": <wall ms>}`; `GET /api/pair/browser/<pairId>` polls and
  `DELETE` gives the request up, each with the token in the request header `x-agora-poll` (a token in the URL is ignored). A poll answers
  `{"pending": true, "expiresMs": N}` or `{"pending": false, "outcome": "approved" | "denied" | "expired" | "closed"}`; `approved` carries
  the session in `x-agora-session`. Differences from literal proto3 JSON, none of them a schema change: `pairId` is hex (as the window
  keeps ids) and `expiresMs` is a number.
- **Errors** are `{"error": "<stable code>"}`: `pair.limit` (429, `Retry-After`), `pair.unknown` (404: a wrong token, an unknown or
  already collected id, and a bad id look the same), `protocol.invalid_message` (400, a name that is not bounded text: 1 to 64 bytes,
  no control, bidirectional or zero-width character), and 404 with no body for a hub that does not pair. A locked-out address
  receives `pair.limit`.
- **Not behind the switch** (section 2). Admission is checked first: an address locked out, over 3 a minute or 20 in 10 minutes, the hub's
  3 pending (a refused request makes no card and no notice and tells when room appears) and the address's 1 pending. A request is kept
  3 minutes, plus 30 seconds so a late poll still hears how it ended, then forgotten.
- **Polling:** one poll per token every 2 seconds, 60 a minute per address key, 300 a minute for the hub; one over the rate is `pair.limit` and
  changes nothing (it adds no time). Five wrong tokens or ids in a minute from an address lock that address out for a minute (browser
  failures never touch the machines' switch). The token is hashed (SHA-256) and the hashes compared without an early exit; only the hash is kept.
- **Who is signed in.** `PairApprove` names the approving window's user (`Pairing::approve_as`); the poll that collects it makes the session for that
  user (the owner of a hub without users: the hub's one owner), audited as `sign_in` with origin `pair <address> <browser>/<system>`, beside
  `pair.request` and `pair.issued` (who `pair:<address>`, node `browser`). Never in the audit trail or a log: the number, the poll token, the session.
- **The client address** is the one `web.rs` works out for every request: a trusted proxy's header, else the peer, and never a forwarded header
  on its own. An address nobody could tell is one shared key (so one pending request at a time) and the card shows no address.
- **The sign-in screen** asks (`Ask the owner to approve this browser`, `net/session.ts` `askToSignIn`, `pollApproval`, `cancelApproval`; `useSignInFlow`): the page keeps the id and the poll token in memory only, polls every 2.5 s (or the `Retry-After`), signs in with the session of the one poll that finds it approved, and gives the request up when the screen goes away. The code form stays beside it.
- **Cards.** A browser's request is a card of kind `browser` like a machine's, with the number, for owner windows only; `pending_node_id` is
  nothing for it, so a browser's name is never checked against enrolled machines.
- **Allow and trust in one press** (A5.2, t-6758). Three optional fields, no new message, capability or error code: `BrowserPairRequest.device` (2),
  `PairRequested.device` (8) and `PairApprove.endorsement` (3). The browser sends its own device key with its request, as the proto3 JSON of
  `DeviceRegister` (`deviceId`, `name`, `publicKey` and `signature` in base64, `signedAtMs`): the proof of possession of ADR-0061, signed over
  `agora-device-register-v1`. The hub checks it **after** the limits and the name (a request over a limit never makes the hub verify a signature):
  a bad id, name or key, a signature that does not verify or a time more than 10 minutes off is `protocol.invalid_message` (field `device`, 400)
  and makes no request and no card. The card carries it to owner windows; a window computes the key's **fingerprint** itself (never taken from
  the hub) and shows it beside the number; the waiting browser shows the same fingerprint beside its number, and the card says to compare both.
  When the approving window is a device the machines trust, the card also offers "Also trust it on my machines", unticked until the owner has compared the fingerprint: the approval then
  carries a `DeviceEndorsement` that window signed (`agora-device-endorse-v1`, every machine, 90 days). The hub (`pairing_net::approve_trusting`, `Pairing::approve_browser_trusting`)
  accepts it only for exactly the device the pending request carries (id, key and name; else `protocol.invalid_message`, field `endorsement`),
  and, **under the pairing state and only for a request that is still pending**, registers that device under the approving person
  (the same proof checked again) and checks the endorsement against the approver's own registered device, both in **one transaction**
  (`Devices::register_endorsed`: a registered device of the person is authority by itself, so a refused endorsement must not leave the card's key
  registered; `record_endorsement`'s rules: a device the person does not have, a wrong signature, an expired or over-long one are refused with the device
  errors of ADR-0061); the request is approved in the same step. A refusal of either leaves the request waiting with nothing trusted and nothing registered, so
  the owner can still allow the sign-in alone (the card says so and the box can be cleared), and a card that ran out before the press
  registers and trusts nothing. After the approval the endorsement is carried to the person's machines on the `DeviceEndorse` path and
  audited `pair.trust` (who the approver, node the device id) beside `pair.approve`. The hub makes and widens nothing:
  each machine trusts the device only if it trusts the endorser. Without the field everything is as in A5.1; an older hub drops the unknown
  fields and the card offers sign-in only. Tests: `pairing_net::tests` (`a_browsers_device_with_a_good_proof...`, `the_proof_is_checked_only_after_the_limits`,
  `allow_and_trust_registers_the_device...`, `a_refused_trust_leaves_the_request_waiting...`, `a_member_or_a_viewer_cannot_trust_a_device`),
  `crates/agora-protocol/tests/pair_device.rs` with fixtures in `schema/fixtures/pair-device/`, and the web tests `net/pairTrust.test.tsx`,
  `net/pairing.test.ts`, `net/session.test.ts`, `components/pairing.test.tsx`.

## 15. Names and discovery, as built (choices the design left open)
Built in `crates/agora-hub/src/names.rs` (which names), `leaf.rs` (issuing and replacing the leaf), `discovery.rs` (both halves of the UDP exchange), `tls.rs`
(`TlsSlot`), `crates/agora-platform` (`interface_addresses`), `crates/agora/src/hubcli.rs` (wiring) and `joincmd.rs` (the finder's screen).
Tests: unit tests in the first three files, `crates/agora/tests/pair_node.rs` (a real hub with a real listener and the machine's real client) and `pair_cli.rs`.

**The leaf's names (section 5b).**
- Which names: the `--name` values (kept first, in the order given, lower-cased, one trailing dot dropped, an IPv6 literal with or without brackets), `localhost`, the host name (only
  when a certificate can carry it: letters, digits, `-`, `.`, `_`), then addresses. A listen address that is a specific address names that address alone, even
  a loopback one (the owner chose it), and an IPv4-mapped one (`::ffff:a.b.c.d`) names its IPv4 address too, the one machines dial; `0.0.0.0` names every address of every interface that is up, IPv4 only; `::` names IPv4 and IPv6 (a dual-stack socket
  serves both). Always left out: loopback, unspecified, multicast, broadcast, IPv4 link-local (169.254/16), IPv6 link-local (fe80::/10, which needs a zone a
  certificate cannot carry) and IPv4-mapped IPv6. Order: owner names, `localhost`, host name, IPv4 ascending, IPv6 ascending (so the same set is the same
  list; a temporary (privacy) or deprecated IPv6 address is not named: Linux says so through `/proc/net/if_inet6`, Windows through the suffix origin and
  lifetime, macOS does not say through `getifaddrs`, so it is not filtered there). At most 16 names; an owner name is never cut (more than 16 `--name` values, or a name a certificate cannot carry, refuses with `pair.names_missing`),
  addresses past the cap are cut from the end.
- Extra names (ADR-0067 rung 3): `agora remote tailscale` writes the machine's tailnet name and addresses to `<hub dir>/remote-names` (checked names only, at most 4). The hub reads it at start (they are then owner names) and every 3 seconds while it runs, and at every `PairOpen`; a name that is new makes it issue a new leaf from the same CA exactly as below (`Leaf::with_extra`). No message from the network supplies a name.
- At start (ADR-0184) the hub may reuse its generated server certificate and key from the private, atomically replaced
  `server-pair.json`. The diagnostic copy must match, the selected names must match exactly, the key must match, and the
  certificate must verify as a server under the current CA outside the renewal window. Otherwise the hub issues a fresh pair.
  The previous-CA trust window after a takeover still forces reissue (ADR-0086). Remove the pair while stopped to force rotation. The private file stays on this machine.
- When the leaf is replaced at runtime: at every `PairOpen` (a window's or `agora pair open`'s), **only when a wanted name is not in the leaf**. An address
  that went away does not force a new leaf, and the old names stay until the next re-issue. The new leaf is made by the same CA (its fingerprint and every
  enrolled node are untouched), written to `<hub dir>/server-cert.pem` (atomically and owner-only, `agora_platform::write_private`; **before** it is switched on, so a file that cannot be written
  refuses the open with `pair.names_missing` reason `write` and changes nothing), and put in a `TlsSlot` that the accept loop reads for every new connection. A
  connection that is already open keeps the certificate it started with. The slot also carries the leaf's hash, so a pairing session freezes the hash of the
  certificate **its own connection was shown** (`Pairing::request_on`), not the hub's current one: a leaf replaced between a machine's handshake and its
  request cannot make the two numbers differ.
- Failure: at start a system that will not list its interfaces does not stop the hub (it carries the names it knows, and says so); at `PairOpen` it **refuses**
  with the new error code `pair.names_missing` (`reason` is `interfaces`, `invalid`, `too_many`, `issue` or `write`; `names` is the list concerned), the switch stays
  closed, and the sentence tells the person to start the hub with `--name ADDRESS`. Interfaces are only listed for a wildcard listen address.
- `agora doctor` keeps reading `server-cert.pem`; the hub prints `The hub's certificate names: ...` at start.
- **What `agora pair open` tells the owner to type (#943, RM-07).** Only an address the hub listens on **and** its certificate names, since a machine refuses
  any other (`pair.name_unverified`). After `PairOpen` (which re-issues the leaf first when a name is missing) the command reads the listen address from
  `<hub dir>/listen` and the names from `<hub dir>/server-cert.pem` (`paircmd::join_hint`, no I/O, unit-tested). A loopback listen address: it says the hub
  listens on this computer only, so another machine cannot reach it, and how to make it listen on the network: first on this computer's address on it (the
  private or 100.64/10 IPv4 address of an interface that is up, `agora --listen ADDRESS:PORT`, then `agora down` and `agora`; `--listen` for a hub run by
  hand; with several such addresses it lists them all and asks for the one on the other machine's network instead of picking one, #993), with `0.0.0.0:PORT` as the fallback, said plainly to listen on every IPv4 interface, a public one too (reaching the listener is broader than opening the
  switch, though a join still needs the number). It offers only a join from this same computer (the loopback address it listens on, else `localhost`, whichever
  the certificate names). Addresses are offered only where the hub surely listens: a specific address alone; for `0.0.0.0` the certificate's IPv4 addresses;
  for `::` its IPv6 addresses only, because whether `::` also serves IPv4 depends on the system (the listener does not set `IPV6_V6ONLY`, and Windows binds it
  IPv6-only), never a loopback one. For a wildcard listen address the command lists this computer's interfaces (the only I/O besides the two files; the
  list is passed to `join_hint`), because the leaf keeps the addresses it names while the wanted ones are covered, so an address an interface no longer has
  (a changed DHCP lease) can still be in it (#993): an address of an interface that is up comes first, in the certificate's order; one no interface that is up
  has now is listed apart, as an address that may be old or may lead here through the network (an address in front of a NAT given with `--name`), never as one
  the hub surely answers at. When the interfaces cannot be listed, every address counts as present. The first present address is the one to type, the rest are
  listed. The certificate's DNS names other than `localhost` are listed as names that *may* reach the hub if the network resolves them to this computer, never
  as a promise; with no present address to offer, the first name is suggested with that condition, else the first address no interface has, with the same
  condition. None: it says so and suggests `--name ADDRESS`. It no longer suggests the computer's host name as the address to type.

**Discovery (section 3).**
- Port `DISCOVERY_PORT` = **7446**, UDP, IPv4 and (M7.5) IPv6. IPv6 has no broadcast: see "IPv6" below.
- The request goes to the **limited broadcast** address (255.255.255.255) and to **each interface's directed broadcast** address, from a socket bound to that
  interface's address, repeated every half second for three seconds. No multicast.
- The responder (a thread of `agora hub run`) **binds `0.0.0.0:7446` only while the switch is open** and unbinds (and the thread ends) within half a second of it
  closing or timing out; nothing listens while closed. A port another process holds is not an error: the hub stays silent.
- It answers a datagram only if it starts with `AGORA-DISCO1` and is **at least 128 bytes**; the reply is a `HubAnnouncement` of at most 108 bytes (name cut to
  48 bytes, version to 16), so it is never larger than the request. The reply carries the hub's host name, the port of its `wss://` listener, the SHA-256 of
  the CA certificate and the version, and nothing else: no address list, no secret, no certificate, no node or project name.
- **Only an address in the leaf is announced.** The announcement has no address field: the finder dials the address the reply came from. The responder finds
  the address the system would send from toward the asker (a UDP socket "connected" to it sends nothing and only picks a route) and answers only when that
  address is one of the leaf's IP names. A query that reaches the hub on another address (a VPN card the leaf does not name, loopback) gets silence.
- Rate limits: **10 replies a second for the whole hub, 3 per 10 seconds per source address** (a sliding window each; the table holds 32 sources and a full table
  drops new sources, never forgets old ones). The limits are checked before anything else is done.
- The finder lists each hub once, even when it answers from several of its addresses (the first address that answered), and **keeps at most 8 hubs**. It reads
  at most 32 datagrams per socket per pass and looks at its deadline inside the receive loop, so a flood of answers can neither grow the list nor hold it
  past its three seconds (tested with a flood). It ignores anything that is not a well-formed `HubAnnouncement` of at most 128 bytes with accepts-pairing, a
  port, a 32-byte fingerprint and a name and version of plain text (no control, bidirectional or zero-width characters).
- **IPv6 (M7.5, ADR-0065 decision 4).** A finder asks the link-local group **`ff02::7446`** on each interface that is up, not loopback, with an IPv6 address
  and an index (`agora_platform::InterfaceAddr::index`), at the same time as the IPv4 search, and lists each hub once across both. Each query
  leaves from a socket bound to that interface's own link-local address, so the hub sees the link-local source it answers whatever address the
  system would choose for a multicast destination (Windows picks a routable one); an interface without a link-local address is not asked.
  When the system refuses every query a search sends (`agora_platform::send_refused_by_privacy`: macOS's Local Network privacy answers
  `EHOSTUNREACH`, a firewall `EPERM`), `agora join` says so (on macOS with the System Settings path) instead of "no hub answered". Where sending to
  the local network needs a permission (`agora_platform::NETWORK_SEND_NEEDS_PERMISSION`, macOS) the sends are counted per kind: the search counts as
  refused when every limited broadcast (`255.255.255.255`) and every multicast send was, even if a directed broadcast went out. A dial to a typed or
  chosen address that the system refused (`agora_platform::connect_refused_by_system`: there "no route to host" too, elsewhere only "not permitted",
  since a machine that is off answers "no route") is told the same way (`join-dial-refused-macos`, `join-dial-refused`), not as "is the hub running?".
  `agora node enroll`, `agora tui --hub`, `agora panel` and the desktop app's connect screen tell that dial apart in the same way on macOS (F517955 to F517959).
  The responder, while open,
  has a second socket on `[::]:7446` that carries IPv6 only (`agora_platform::bind_udp_v6only`, `IPV6_V6ONLY` set before the bind, so it never takes the
  IPv4 path) and joins the group on each such interface; an interface the system will not join is skipped quietly (the switch opens all the same, and
  `Responder::listening6` says which interfaces listen), and with none only IPv4 answers. Closing the switch drops the memberships with the socket.
- **`AGORA-DISCO2` and the addresses.** An IPv6 reply comes from a link-local address, which a certificate cannot name (it needs a zone), so the finder could
  not verify the hub there. The finder therefore asks with **`AGORA-DISCO2`**: the same shape padded to **512 bytes**, and its reply is a `HubAnnouncement`
  that also lists, in `addresses`, the addresses the certificate names that a machine could dial (never loopback, unspecified, multicast or link-local), at most
  8 and as many as fit 512 bytes, so it is still never larger than its request. A DISCO1 request (and a short DISCO2 one, which is neither) is answered as before,
  with no addresses; an IPv6 query is answered only as DISCO2, only from a link-local source whose scope is an interface the responder joined (the socket also receives datagrams sent to the hub's routable IPv6 addresses, which on an unfirewalled IPv6 network could come from anywhere: silence), and only when there is an address to list. The addresses are **hints**: the finder offers only one
  in the prefix of the interface it heard the reply on (`on_link`), never one off that link, and a reply with none is not offered; the CA fingerprint the person
  confirms stays the trust step, and the machine refuses a delivered CA that differs from it. Rate limits count a link-local source per interface (its
  scope), and replies go only to the request's own source. The IPv4 search still sends DISCO1 and dials the reply's source address, as before.
- **`AGORA-FIND1`: a machine finds its own hub again (ADR-0086 step 3, `docs/design/hub-takeover.md`).** A machine whose hub has not
  answered for 60 s asks the LAN where its group's hub serves now, then asks again every 60 s, the wait doubling to 10 minutes. It uses
  the same port and the same finder limits as DISCO, over IPv4 broadcast (limited and directed) and, at the same time, IPv6
  multicast to `ff02::7446` on each interface that has a link-local address, sent from that address (as DISCO2's query is, the only
  source a hub answers over IPv6). The IPv4 search and each interface's IPv6 query carry their own nonce, since a hub answers a
  nonce once. Over IPv6 a hub that answered is offered at the address it announced on the link its answer came in on, never its
  link-local source; an answer with no address on that link is not offered.
  - **The request** is the 11 bytes `AGORA-FIND1`, a 16-byte random nonce and the 32-byte tag
    `HMAC-SHA256(key, "agora-find1" || nonce)`, padded with zero bytes to **512 bytes**. The key is the 16 bytes the group id's hex
    encodes. The group id itself is never sent.
  - **Who answers.** A hub that **serves** (not one that stepped down) answers whether or not its pairing switch is open: the
    responder keeps its sockets bound while the hub serves. It answers FIND only, and DISCO only while the switch is open.
  - **When it answers.** Only when the tag matches its own group's, compared in constant time.
  - **The reply** is a `HubAnnouncement` of at most the request's size: name, port, the dialable certificate addresses as for DISCO2,
    and `epoch`, the hub's current epoch. It has no `accepts_pairing` and no fingerprint.
  - **Limits.** The same per-hub and per-source rate limits as DISCO, counted together.
  - **Replays.** A nonce the hub has answered is dropped without an answer (it keeps the last 4096 for as long as it serves), so a
    request captured on the LAN and sent again from another address gets nothing. On a switched LAN that sender could not see the
    unicast reply otherwise.

  A LAN observer sees nonces and tags only and cannot make a hub answer without the group id. The reply is a hint: the machine then
  fetches the record (below) and trusts only what the owner's signature on it says.
- **The record by `GET`.** `GET /.well-known/agora/hub-record/<nonce>/<tag>` on the hub's `wss://` listener, over TLS that the
  fetching machine does not trust yet, answers the hub's current `HubRecord` (protobuf, `application/x-protobuf`).
  - **The path.** `<nonce>` is 16 bytes and `<tag>` is `HMAC-SHA256(key, "agora-record" || nonce)`, both in lowercase hex.
  - **What else gets a 404.** Anything else under that prefix, a wrong tag, a nonce this hub process already answered (it keeps the
    last 4096) or a hub with no record all get the same plain 404 as a path that does not exist.
  - **Limits.** The same per-source rate limit applies. Like DISCO's, its table of at most 32 sources forgets the ones whose window
    has passed when a new source finds it full, so addresses that asked long ago never shut the record out (t-832).
  - **Vectors:** `schema/fixtures/signing/hub-find-v1.json`.
- **`AGORA-VOTE1`: a candidate asks the members for votes (ADR-0086 Amendment E; answered since t-3558 S5a, asked since S6a; both
  inert until the capability is stated).** With automatic
  takeover on (a hub record whose takeover part is in force), a listed candidate whose own standby has not heard the hub for 90 s asks
  each listed member for its vote, on the same port as FIND. A standby listens for these requests only, and only while its machine is
  listed in a takeover part in force.
  - **The request** is **1200 bytes**, zero-padded: the 11 bytes `AGORA-VOTE1`, a 16-byte random nonce whose first byte is never `A`
    (0x41: the request would begin `AGORA-VOTE1A` and read as an answer, which a voter leaves unanswered; a candidate turns that byte
    into another), the 32-byte tag
    `HMAC-SHA256(key, "AGORA-VOTE1" || nonce || length || body)` under the group key (as FIND's), the body's length (2 bytes, big
    endian) and the body, a `TakeoverVoteRequest` (`pairing.proto`): the epoch the candidate follows, its node id, the record hash
    (SHA-256 of the takeover part's signed bytes, `agora-hub-record-takeover-v1`, docs/specs/protocol.md "The hub record"), its node
    certificate (DER) and its signature.
  - **The request's signed bytes** (the candidate's node certificate key, ES256): `agora-takeover-vote-request-v1`, one NUL byte, then
    `F(group_id) F(epoch) F(candidate_node_id) F(nonce as 32 lowercase hex) F(record_hash)`, with `F` as for the hub record. So a group
    member that is not the candidate cannot spend the voters' one vote of an epoch in its name.
  - **The answer** is the 12 bytes `AGORA-VOTE1A`, the body's length (2 bytes, big endian) and a `TakeoverVote` body: the epoch, the
    candidate, the voter, `granted` or a `refusal` code (`hub_heard`, `other_candidate`, `not_listed`, `not_in_force`, `record_differs`,
    `epoch_differs`), the request's nonce echoed, the voter's node certificate (DER) and its signature. It is never larger than the
    request and goes only to the request's source; an answer that would not fit is not sent (the voter keeps its vote, the candidate
    counts that member as not answering).
  - **The vote's signed bytes** (the voter's node certificate key, ES256): `agora-takeover-vote-v1`, one NUL byte, then `F(group_id)
    F(epoch) F(candidate_node_id) F(voter_node_id) F(granted as 1 or 0) F(refusal) F(nonce as 32 lowercase hex) F(record_hash)`. The
    group and the record hash are signed but not sent in the vote: both sides know them.
  - **Who answers, and what counts.** A voter answers only a request whose tag matches its group and whose certificate chains to the
    group's hub CA of its kept record, names `candidate_node_id`, carries the serial and key hash its copy holds for that machine (not
    revoked) and verifies; anything else gets no answer, as a wrong tag does. Amendment E's rules then decide the vote, which is kept on
    disk before it is sent. A candidate counts one answer per listed member, only one that echoes a nonce of its current round and
    passes the same certificate checks.
  - **Limits and replays.** The same per-source and per-machine rate limits as FIND and DISCO, counted together; a nonce answered once
    is not answered again (the last 4096).
  - **The voter as built** (`agora_hub::vote_answer`, run by `agora hub standby run`): it listens on 7446 (IPv4 any, and IPv6 with the
    group joined) only while its node's kept record has a takeover part in force, signed by one of the owner's devices that node trusts,
    that lists its machine; it reads those facts again every 5 s, never per datagram. It never votes for its own machine (no answer),
    keeps its book in `<standby dir>/votes` (`<epoch> <candidate>` per line, written durably before a first vote leaves; a book that
    exists but cannot be read, or holds a line that is not a vote, keeps it from listening: it never forgets a vote), and logs a first
    vote, and a vote given again or a refusal at most once a minute per source. Its rate limits and the nonces it answered are kept
    while it stops and starts listening. A candidate's certificate is checked against the copy's enrollment table (its serial, node
    and key hash, not revoked); a candidate with a certificate of the CA before a takeover, or with no key hash on record, gets no
    answer.
  - **The candidate as built** (`agora_hub::vote_ask`, run by `agora hub standby run` beside the voter, S6a): every 5 s it checks
    whether Amendment E lets its machine ask (a candidate of the part in force it keeps, its copy not fenced, its standby silent for
    90 s plus 30 s for each candidate before it), and then whether the takeover it would run passes every refusal that can be known
    before it runs (`could_take_over`, `takeovercmd::auto_refusal`): a copy a takeover takes (not revoked, withdrawn, fenced, diverged
    or unsure), its lag known and none at the last contact, a hub folder absent or empty, this machine's terminal key one of the
    owner's devices both its node and the copy hold, the copy's record there and of this machine's group (the node keeps that group's
    record or pinned its CA), the node's kept record readable and not of a newer epoch, and none of the old hub's addresses answering
    (the copy is looked at as the takeover looks at it, once while it does not change). What only the takeover can know (its new CA,
    its certificate's names) is not checked. Only then, at most every 11 s, a round: its own vote, kept in the voter's book
    (a machine that voted for another candidate at the epoch never asks there), one request per socket with a nonce of its own
    (IPv4 limited and directed broadcast from each interface and the IPv6 group on each interface, as `AGORA-FIND1` reaches the LAN;
    each sent once, since a nonce is answered once), and the answers for 3 s, counted as above on a new tally each round; only an
    answer that echoes one of the round's nonces takes one of the 256 places a round reads. **The
    members must share a LAN or link with the candidate**: nothing holds their addresses (a follow-up).
  - **The takeover a won round starts** (S6b): the round's winner writes `<standby>/auto-takeover` (private and durable: the epoch and
    takeover hash of the record its votes were for, this machine, its voters, the time) and starts `agora hub takeover --from-standby
    --yes --old-hub NAME --auto --listen 0.0.0.0:PORT [--name N]...` detached and, on Linux, in a systemd scope of its own, since the
    takeover stops the standby's own run and a stop of its login service (`KillMode=control-group`) would end it with it; where that
    cannot be (no working scopes under a service; Windows), the candidate does not ask for votes at all (`scope`, logged), so an
    epoch's votes are never spent on it. The takeover takes the file once, never
    through a link nor from a file others can write, and goes ahead only on one at most 30 s old, for this machine among its voters and
    for the record the copy holds; before it stops the standby it checks once more every refusal the candidate checked, the old hub's
    name and the listen. A takeover that refused after that stop leaves the standby running again without a known lag, so **one attempt
    is made per outage**; nothing is retried. On success its record carries none of the takeover part's four fields, its audit has
    `hub.takeover_auto[epoch=N,voters=a+b+c]`, the machine's roles name the hub on that listen and folder, the hub starts as its other
    roles do (its login service when it has them, else under its own supervisor), and its node follows the new record; a step of these
    that fails is audited as `hub.takeover_auto_after[step=…]` and said in the takeover's log (`<Agora folder>/logs/takeover-auto.log`).
  - **The automatic record's addresses**: the hub listens on every IPv4 address on the port of the old record's first address, and its
    record names the owner's `hub_names` first, then host names, then addresses by how likely another machine reaches them: tailnet
    (100.64/10), 192.168/16, 10/8, 172.16/12, other IPv4, IPv6 (at most 8 are kept). Docker's bridges are in 172.16/12 too, so on a
    machine whose LAN is also in 172.16/12 and that has more than a few bridges, the LAN addresses can still be cut: name them in
    `hub_names`. A listen that would reach the internet without a screen password, or a record with no address, is refused before any
    vote is asked (`listen`, `no_address`). Inert until the capability is stated (S6c).
  - **Vectors:** `schema/fixtures/signing/takeover-vote-request-v1.json` (the request's signed bytes, and one request and answer
    datagram with its tag) and `schema/fixtures/signing/takeover-vote-v1.json` (the vote's signed bytes). The schema supplement
    (`docs/reviews/2026-12-06-auto-takeover-schema-supplement.md`) named `schema/fixtures/hub-record/` for the takeover vectors; they are
    in `schema/fixtures/signing/` beside the v1 vectors.
- Windows: the interface index (`GetAdaptersAddresses`) and the IPv6-only socket (`WSASocketW` with `IPV6_V6ONLY`) are built too (32822f12c,
  9586a7ba6), so the responder joins `ff02::7446` there as on Linux and macOS (a probe on WHITE with that socket received a datagram sent
  to the group on each of six interfaces; a full `agora join` over IPv6 to a Windows hub is not yet run).
- **Discovery is never silently trusted.** `agora join` without an address always asks, at a terminal, even for exactly one hub: it shows the hub's name, its
  address and a short fingerprint of the hub's certificate authority (the first 12 bytes of the SHA-256, 24 hex digits in 6 groups of 4, for example
  `566A D067 41A8 B995 CD07 C464`, one shared function) and says "compare it with what `agora pair open` shows on the hub". `agora pair open` and
  `agora pair status` print the **same** short fingerprint on the hub's screen (tested on real processes). With one hub the person answers yes or no; with several
  the person types the number of the one whose fingerprint matches. **Both questions use the same terminal-only reader as the owner's approval**
  (`agora_platform::read_confirmation`): typed-ahead input is discarded, an answer that comes less than 700 ms after the question is ignored (three tries), and
  nothing is echoed (so a chosen number is typed blind). With no terminal discovery chooses nothing (`pair.discovery_unconfirmed`, exit 2, "give the address").
  When the address is typed, nothing changes: no fingerprint is asked.
- **The delivered CA must be the confirmed one.** The machine keeps the full SHA-256 of the announced CA (`Wanted::expected_ca`) and, after the hub delivered its
  certificate authority and every other check passed, compares the SHA-256 of the delivered CA's DER with it; any difference is `pair.ca_mismatch` (machine-local,
  never sent) and nothing is stored (tested, with one flipped bit). The machine compares all 32 bytes; the person compares 12.
- **What protects, and what does not.** A party on the network can announce a hub of its own, or copy a real hub's public name, port and fingerprint. The number
  (section 5) does **not** protect here: it defends against a relay between the machine and the real hub, but a rogue hub that the machine actually dials is its own
  approver, shows a card to nobody and approves at once. Against a rogue hub the **only** protections are (1) the person comparing the announced fingerprint with
  the one on the real hub's screen (a rogue that announces its own CA shows a fingerprint that is not the real one), and (2) the machine's check of all 256 bits: a
  rogue that copied the announced name, port and fingerprint cannot present the real CA (it does not hold its key, so it cannot issue a leaf that chains to it) and
  fails with `pair.ca_mismatch`. Not protected: a person who confirms without comparing, and the shortness of what a person compares (96 bits: making a look-alike
  CA that matches is an offline search of about 2^96 attempts, out of reach today, which is why the machine still compares all 256 bits).
- **Availability only.** The finder's list is keyed by CA fingerprint, name and port, not by address. A rogue that copies those and answers first can make the
  finder list its address instead of the real one, which ends in a failed join (`pair.ca_mismatch`, nothing stored), or fill the 8 slots with look-alikes; it
  cannot make a join succeed against itself and cannot remove a real hub's answer. It cannot learn anything secret: the
  announcement and the query hold only public data.
- Platform: `std::net::UdpSocket` needs no platform code. `SO_REUSEADDR` and `SO_EXCLUSIVEADDRUSE` are not set (two hubs on one machine: the second stays silent).
  Broadcast reception was measured by hand on Linux (a real hub and `agora join` on one machine, LAN and VPN cards); CI measures the same code over loopback
  (`discovery.rs`, `pair_node.rs`) because runners may block broadcast. macOS and Windows broadcast is **not measured by hand**.
- `agora_platform::interface_addresses` (Linux and macOS `getifaddrs`, Windows `GetAdaptersAddresses` with unicast addresses only) is exercised on all three
  systems by `crates/agora-platform/tests/interfaces.rs`; the Windows code was written without a Windows machine and is checked by CI only: **unmeasured by hand**.
