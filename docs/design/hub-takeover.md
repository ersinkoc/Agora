# Hub takeover: manual (ADR-0086 step 3, M3.9)

Design agreed on 2026-12-02 by agent-86 and agent-113 (decisions a, b, f, g as proposed; c, d, e with changes 1 to 5, folded in
below; the schema in section 5 OK'd under the maintainer's standing approval). Builds on step 2 (the signed hub record, done:
79b2ae99d, e7b7d7fec, 36b1fb35a, 274559f35, 25f5cc661, 416e6339a) and step 1 (export/import, fc346e308). ADR-0085 is Accepted and
its `RenewRequest` exists (`uplink_client.rs` `renew`).

## 0. Scope

Step 3 makes **one manual takeover** work end to end, with real-process partition tests. It does not replicate continuously (step 4):
the new hub starts from **the last `agora hub export`** of the old one, so the RPO is the export's age, and the note says so to the
owner at takeover. It does not take over automatically (step 5).

**Proposed: no dormant standby service in step 3.** A standby process only earns its cost once it receives a stream (step 4).
In step 3, the machine that takes over is any machine with a node, the export file and an owner device. `agora hub takeover`
imports, rotates the CA, signs and publishes the record, then starts the hub unit the way `agora service install` does today.
(Decision a.)

## 1. The takeover, on machine B (`agora hub takeover --from EXPORT [--name N] [--listen ADDR] [--yes]`)

1. **Refuse** before any change if:
   - a hub already serves from B's hub folder;
   - the export's group id has no record (the owner never confirmed step 2's card, so there is no epoch to bump);
   - B's own node is not enrolled in that group: its `<data>/hub-record` group, or its pinned CA, differs from the export's
     record;
   - B's **terminal device key** (`agora-tui` `device.rs`, the key the TUI and the CLI already sign approvals with) is not an owner
     device. It must be in B's node `trusted-devices` and `trusted-devices.owners`, and the export's `user_devices` must name the
     owner as its person, not revoked.

   Each refusal is a stable error code with a locale line (`hub.takeover_*`, below).
2. **Show and confirm** at the terminal, in this order:
   - the old hub (name, epoch, addresses);
   - the state's age ("state as of <export time>; what <old hub> did after that is not here");
   - B's new addresses;
   - the new CA's fingerprint, in the `agora hub fingerprint` form.

   The prompt asks for the old hub's name typed back, not y/N. `--yes` skips the prompt only when stdin is not a terminal.
3. **Import** the export into B's hub folder (step 1's `import`, refusing a folder with state unless `--replace`).
4. **Make a new CA** on B (`ca.pem`, `ca.key`, never copied; ADR-0086 section 3, option E) and the server certificate for B's
   addresses.
5. **The record:**
   - group: the export's;
   - epoch: the old epoch + 1, serial 1;
   - `hub_name` and `addresses`: B's;
   - the new CA's PEM and fingerprint;
   - `previous_record_hash`: the hash of the export's record;
   - `issued_at_ms`: B's clock;
   - signer: the terminal device, signing `agora-hub-record-v1` exactly as the window does.
6. **Publish locally** through a takeover variant of `check_publish`. Step 2's check stays unchanged for the window: same epoch,
   same CA, a higher serial. The takeover variant accepts exactly epoch + 1 with a new CA. The signer is checked against the imported
   `user_devices` (the owner's, not revoked) and against B's node trust files. The variant writes audit
   `hub.takeover[epoch=E]` (signer, old hub name) and the event `HubRecordPublished`.
7. **Start serving.** The TLS client verifier accepts, besides the new CA, a client certificate of the **previous** CA (from the
   old record's `ca_cert_pem`) only when all of these hold (change 1):
   - its serial is in the imported `devices` table and not revoked;
   - its public key's SHA-256 (of the SubjectPublicKeyInfo) equals the one recorded for that serial;
   - its machine name matches the node ID in that same enrollment row;
   - the takeover was less than 90 days ago.

   The old CA is trusted only for the identities already recorded in the imported enrollment table. Reusing an enrolled serial
   with a different key or node ID is refused.

   **The key is not recorded for every serial today.** `devices.csr_key_hash` (SHA-256 of the public key) is written only for
   certificates issued by renewal (ADR-0085); the two enrolment inserts (`enroll.rs` 295, 333) write the serial only. So step 3 also:
   - writes `csr_key_hash` at enrolment, from the request's key;
   - fills it, while still NULL, on each node's first mTLS connection to A (the key of a certificate A's own CA issued and that
     machine presents), as `first_seen_ms` is filled today;
   - adds no column and no store migration: the column exists.

   A serial whose key is still NULL at the takeover is refused on B. That node joins again with the owner's approval
   (ADR-0085 point 4), and `agora hub takeover` lists such machines before it asks to confirm.
8. **Tell the old hub** (change 5), best effort, at once and then hourly for a day. There is one proof path, the one every node
   uses:
   - **B's own node** (NB), which follows the new record like any node, dials A's addresses from the old record, with its old-CA
     client certificate, which A accepts as it always did.
   - Its `Hello` carries `hub_record` (the new record).
   - A checks it as in section 3 and steps down.

   There is no new endpoint and no hub-to-hub connection. If NB cannot reach A, the next node that has followed and reaches A does
   the same.

The step also writes `<hub dir>/hub-record-epoch<E>.bin` (the signed record) for `agora node follow` (section 2, iv).

**An export older than the record this machine keeps (F517603, t-12881).** Its takeover makes a second record of an epoch that is
taken, and every machine that kept the newer record refuses it. So:
- with `--yes` it is refused, and nothing changes;
- at a terminal it is said before the question, with what follows from it, and the typed name decides;
- a newer record that arrives while the question stands is refused, since the person was not told of it;
- a kept record that cannot be read is refused.

A refusal after the import (step 3) leaves the copy in the hub folder, and says so: where it is, that a later takeover into that folder
needs `--replace`, and the name under which a database that was there before is kept (t-16074).

The right way is an export of the newer hub. When that hub is lost for good, the old export still leads past it, in two steps: take
over from it into a fresh folder, `agora hub export` that folder, and take over from the new export into a second fresh folder. The
second record is of the epoch after the lost hub's, so the machines follow it. Measured on Linux on 2026-12-22: the hub it makes
refuses the certificate a machine got from the first hub (it trusts only the CA of the record right before its own, here the one the
first step made), and the machine connects again once it is enrolled again with a new code. After one takeover the same machine
connects without that.

**From a standby copy (step 4).** On a machine that keeps a standby copy of the hub, `agora hub takeover --from-standby` takes the
place of `--from EXPORT`: the copy is exported into a private staging folder and this same takeover runs on it, with the standby's own refusals
and its lag check (`docs/design/hub-replication.md` section 7). The RPO is then the copy's lag, seconds, not an export's age. Beside
this section's refusals it refuses:
- a copy whose standby last said anything but that it follows, dials, has no link, or was refused for a reason neutral to group and
  epoch (an allow-list). That covers `hub.superseded` and `older_epoch` (someone took over already), a revocation, a withdrawal, a
  divergence, another schema or group, and any word this build does not know. A copy the standby saw fenced off (`hub.superseded`,
  `older_epoch`, `other_group`) stays refused (`standby/fenced`) even when it said `down` since, and a `state` that is there but not a
  state refuses too;
- a hub record kept by this machine's node with a newer epoch than the copy's, and, failing closed, a kept record that is there but
  cannot be read, or a node folder that cannot be looked in; looked at again once the person confirmed, since the node may take that
  record while the question stands;
- `--replace` (a standby machine has no hub of its own: a folder in use takes `--from EXPORT --replace`);
- unattended (`--yes`): a lag that cannot be told, any position behind beyond `--max-behind-positions`, and an old hub that answers or
  cannot be asked.

**Publishing the replacement (t-13685).** Before asking for confirmation, prepare a new private folder on the destination
filesystem and probe for exclusive rename support. The database, keys and signed record stay private until publication.
A closed database with a remaining sidecar stops publication. A new destination normally takes one exclusive directory
rename. An existing empty destination may be a mount or contain a live database lock. Keep that folder and its lock,
check again under the lock, then install the keys and record before the database. Each new name must be free. Where
exclusive rename is unavailable, create links or, if needed, copy to exclusively created files and sync them. A failed
step rolls back the names this command installed in reverse order, as far as the filesystem allows.

A forced stop before publication can leave a private `.takeover-<32 hex digits>` folder. Never use its keys or distribute
its signed record. A retry leaves it alone and prepares a fresh copy. A stop during individual file moves or a copy can
leave an incomplete destination. Check for an already active replacement before choosing a fresh `--hub-dir` for a retry.
If a takeover record is present but the database is missing or empty, startup refuses to create a fresh database.
An interruption after publication may leave only the startup settings to finish. Check the record before repeating anything.

**Known limit:** a standby that kept running but was cut off from a hub that lived on shows 0 behind from its last contact. Only "last
heard … ago; writes after that are not in this copy" says how old it is.

## 2. A node follows the epoch bump

**Rule change from step 2.** Today a record must name a CA the node already pins. A record of a **higher epoch** may name a new CA
when:
- step 2's checks all pass (an owner device, not limited, not revoked, the same group, the PEM parses as a CA and hashes to the
  fingerprint, and holds nothing else: exactly one block, F2415);
- its `previous_record_hash` chains, or is a gap of a higher epoch, which step 2 already allows and notes.

The same epoch with another CA is still refused.

**Pinning** (agreed with agent-113 while building the node step: the node never needs the old CA as a trust anchor once it follows,
since B issues from the new CA, the node's old client certificate is B's to check, and A is refused by the epoch floor):
- the order is: verify the record, keep it (durable), write `link/ca.pem` as **the new CA alone** (atomic, under the link folder's
  guard), then dial. The CA before is kept as `link/ca.pem.before-<E>` for diagnostics only and **is never read for trust**;
- a crash between keeping the record and pinning its CA is finished before the next dial (`hub_record::reconcile`), only while the CA
  pinned is the one the record was taken from (a machine since joined to another Agora stays there, t-15485): the kept record
  is checked again (the owner's device trusted here now, the signature, the CA hashing to its fingerprint, alone in its PEM) and only
  then pinned. So the folder never pins a CA without the record that names it;
- every writer of the kept record (the node, `agora node follow`, a join) looks at it once more and writes under `<data>/hub-record.lock`
  (t-15663). The lock comes first, then the link folder's guard, for everybody. The node waits at most 5 s for it and judges the offer
  again at its link's next look; `agora node follow` holds nothing while it asks the person, waits 5 s after the answer and then changes
  nothing; a join with a code takes both before it asks the hub, so one that gives up has used no code. A takeover only
  reads the record, and goes on without the lock where the lock file is not there and cannot be made (a data folder that cannot be
  written): the node takes no record there either;
- the dial trusts only the first certificate of `link/ca.pem` (F2415: a folder that pinned a PEM with a certificate appended, before a
  record's PEM had to be one block, trusts only the first, the one the owner signed);
- the node dials the record's addresses first after a takeover (the link's own URL, the old hub's, last);
- the certificate the old CA issued is renewed at once through ADR-0085's `RenewRequest` (`cert_renew::issued_by`), not when a
  third of its life is left; the new hub takes it meanwhile only as a known (serial, key) pair;
- the link folder's own address (`url`) becomes the record's first address when the pin moves (the old one kept as
  `url.before-<E>`, written once per epoch), so a renewal, which dials it, and a later start reach the new hub rather than the old
  one. The address is written **before** the CA, and the CA last (t-832): `reconcile` finishes a follow only while the CA is not
  pinned, so a stop between any two of these writes is finished at the next dial; with the CA first, a stop before the address left
  the old address for good.

**The epoch floor** (change 4): after a takeover (a followed epoch of 2 or more), the node refuses **any** hub whose
`Welcome.hub_epoch` is below the epoch it follows, whatever certificate the hub presented, with `hub.superseded` in its link state.
So a returning or compromised A, still holding the old CA, never gets the node back. On epoch 1 a hub without its record (one
restored from an older backup) is still served, so a restore does not strand every machine.

**A node left behind is visible.** Until its first handshake with a hub at the epoch it follows, `agora status` says "following the
hub of epoch E (name), not reached yet".

**How it learns the record:**

i. **The old hub is alive and reachable**: it offers the record (`HubRecordOffer`, existing) to each connected node before it stops
   serving (section 3).
ii. **The old hub is dead.** The node finds the new hub on the LAN (change 2: the group id never goes in clear):
   - When its hub has been unreachable for 60 s, it sends `AGORA-FIND1`, then again every 60 s, doubling to 10 min.
   - The request is the prefix, a 16-byte random nonce and `HMAC-SHA256(key = group_id, "agora-find1" || nonce)`, padded to 512
     bytes.
   - A hub **serving** answers only when the tag matches its own group id (constant-time compare). Its reply is a
     `HubAnnouncement` (name, port, addresses, epoch) of at most the request's size, rate-limited per source as DISCO is.
   - A nonce the hub has already answered is dropped (a recent set of 4096), so a captured request replayed from another address
     gets no answer.
   - No pairing window is needed. An observer on the LAN sees nonces and tags, never the group id, and cannot make a hub answer
     without it.
iii. **Fetching the record** (change 3, gated the same way). The node fetches the record from a found address over TLS
   **without trusting the certificate**:
   - `GET /.well-known/agora/hub-record/<nonce hex>/<HMAC-SHA256(group_id, "agora-record" || nonce) hex>` returns the `HubRecord`
     protobuf;
   - any other path under it is a plain 404, as for no route at all, under the same per-source rate limit;
   - a nonce is accepted once per hub process (a bounded recent set), so a captured URL cannot be replayed to read the record again.

   Only someone holding the group id can read the internal addresses and the group id. The record then still authenticates
   itself: the node checks the owner's signature before pinning anything, then dials properly, with the CA pinned.
iv. **Off the LAN, or no discovery**: `agora node follow FILE` takes the record file from step 1. The same checks apply (one of the
   owner's own devices trusted here signed it). Then the person at the machine confirms:
   - the terminal shows the old hub, the new one, its addresses and its CA fingerprint in the `agora hub fingerprint` form, with
     "compare it with what `agora hub fingerprint` prints on the new hub's machine";
   - the answer goes through the same terminal-only reader as `agora join` (typed-ahead input discarded, a too-fast answer ignored);
   - a script names the fingerprint with `--yes --fingerprint FP`, and a mismatch is refused;
   - with no terminal and no `--fingerprint`, nothing changes and the command to run is printed.

   A machine with **no record kept** is offered a takeover's record over the hub connection: refused (`hub.record_other_group`), since
   nothing anchors the new CA to its group. Only `agora node follow`, with the person's confirmation in place of that anchor, takes
   it.

**Clients.** `agora panel` and the TUI on a machine with a node point the forwarder at the node's current hub. Through step 2's
record they already do; this step re-reads the link after a follow. A browser pointed straight at the old address sees nothing
until the person opens the new one (ADR-0086 section 5, stated there).

## 3. The partitioned old hub (fencing)

- **Proof, not a number.** A node whose record is newer than the hub's sends the record in its `Hello` (`Hello.hub_record`,
  schema). The hub checks it as a node would, against its **own** owner devices (`user_devices` and the owner mark). If the proof
  holds, the hub **steps down**:
  - it writes `settings hub.superseded` (the record) and an audit row `hub.superseded[epoch=E]`;
  - it exports its database to `<hub dir>/superseded-<E>.db`: its suffix after the fork, kept for the owner;
  - it offers the record to every connected node, then refuses every node and window with `hub.superseded {epoch}`;
  - it keeps serving nothing, even after a restart, until the owner acts. Undoing it means a takeover back with epoch E + 1.

  Without proof (only `known_hub_epoch`), step 2's behaviour stays: the claim is written, that connection is refused, and others
  are still served.
- **During a partition** (the bounded window ADR-0086 section 4 states): A keeps serving nodes that have not seen epoch E.
  It stops when any of three things reaches it with the record:
  - a node that has seen epoch E;
  - B's notify (section 1, point 8);
  - a node that found B by discovery.
- **Agents never stop.** No node stops, pauses or restarts an agent for any of this. A node with no reachable hub buffers as
  today.
- **Pending approvals.** The node re-announces its pending requests after it connects to the new hub (ADR-0086 section 6). To
  check while building: the ledger's restate on resync. If it does not re-announce them, step 3 adds it. Node-side replay
  protection already holds.
- **Divergent work** on A after the fork stays in `superseded-<E>.db`. `agora hub record` on A says it was superseded and where
  that file is. The "apply again" list ADR-0086 section 4 describes is **not** in step 3 (proposed for step 4, once replication
  defines the fork point exactly).

**As built (the hub's first step).**
- The proof is checked against the owner's devices the hub knows: the hub's owner and every person with the owner role, not
  revoked.
- The hub answers a machine behind with a handshake: `Welcome` carries its old epoch, the resume is answered, and the events it then
  sends are read and dropped, never stored or acknowledged. The hub offers the record and waits up to 5 s for the answer, then ends
  the connection with `hub.superseded`.
- A machine that already follows that epoch, or that does not take records, is refused at its `Hello`.
- Connections open when it stepped down are offered the record (the step-2 offer path) and end 5 s later.
- Windows are refused at their subscribe, and an open one ends.
- The record fetch on a hub that stepped down answers the record it stepped down for, since that tells the asker where to go. A miss
  falls through to the routes after it, so it is answered as a path that does not exist would be, byte for byte.
- `agora hub record` on that hub says it stepped down, for which epoch and hub, and where its state is.
- On the machine's side, a hub refused at its `Welcome` (the epoch floor) does not end the dial round: the next address is tried at
  once. The partition tests show it end to end (P2).

**As built (the hub's second step).**
- **Recording the key.** Enrolment and pairing keep each certificate's key hash in `devices.csr_key_hash`, which renewal already
  did. A certificate enrolled before that gets its key hash on its first connection with the hub's own CA. A certificate of the CA
  before never fills it.
- **Trusting the CA before.** A hub that took over (settings `hub.previous_ca` and `hub.takeover_at_ms`) also trusts that CA for
  client certificates for 90 days (`Leaf::with_previous_ca`). It tells such a certificate apart by its signature
  (`tls::identity_with`) with the CA as kept (`Hub::previous_ca_kept`), whatever the time, and takes it only inside the window and
  only as an enrolled, unrevoked serial for the recorded public key and node ID (`server::admits`,
  `Enrollment::is_active_with_key`); after the window it is refused (`auth.device_revoked`) with any key. (White/agent-73's review
  of 6c7bdd0ab: the CA was first asked for only inside the window, so after it a certificate of the CA before was taken as one of the
  hub's own and let in by its serial alone, while a hub started inside the window still held that root.) The TLS layer drops the
  root too when the window ends: a hub started after it never loads it, and a running hub's certificate round runs at the window's
  end and puts in a certificate whose acceptor trusts only its own CA (`Leaf::forget_previous_ca_if_ended`); a renewal after that
  never brings it back. Only a client that sends its leaf alone is named (t-1143): the TLS layer would also take a path through
  intermediates the client sends, and a root's own path length (an Agora CA is `pathlen:0`) does not bind it. So the holder of the
  CA before could sign an intermediate and, under it, a leaf whose own signature is not that CA's. Taken as one of the hub's own
  CA, such a leaf would be let in by its serial alone. A chain with more than the leaf now has no identity (a node sends its leaf
  alone).
- **The takeover record.** `hub_record::check_takeover` and `Hub::take_over` make the next epoch's record the one in force, keep
  the CA before, and write `hub.takeover[epoch=N]` to the audit trail. `agora hub takeover` uses them.

**As built (`agora hub takeover`).**
- `agora hub takeover --from EXPORT [--listen ADDR] [--name N]... [--replace] [--yes --old-hub NAME]`.
- **Checks before anything changes:**
  - no hub answers from the folder;
  - the export is a hub database, and the folder has no state unless `--replace`;
  - `tui-device.p8` exists (it is never made here);
  - this machine's node trusts that key as the owner's (`owner_signer`);
  - looked at in a copy of the export that is then removed: a record exists, the key is the owner's device there, and the
    machine's kept record's group, or its pinned CA, is the export's.
- **The record it makes.**
  - The CA is the folder's own (made when absent), and is refused if it is the old one.
  - The names are those a hub on `--listen` would carry (`new_leaf`). Their dialable addresses must not be empty: a hub on
    loopback names none.
- **What it shows.** The old hub, the export's time, the new addresses and the new CA fingerprint, and each machine with no
  recorded key ("it will need to join again").
- **The confirmation.** At a terminal, the old hub's name typed back through the same reader as `agora join`. Without a terminal,
  `--yes --old-hub NAME`: a script names what it takes over, and a name that is not the export's hub changes nothing. Without
  either, nothing changes.
- **What it does.**
  - It imports (`import_db`, the old database kept aside), runs `Hub::take_over`, and writes
    `<hub dir>/hub-record-epoch<E>.bin`.
  - Without a terminal, or when the person answers no to Amendment F's question, it does not start a service: it says how to start the
    hub on that address, and the `agora node follow` line. That line is for
    this machine's own node too, which still pins the old CA; once it follows, it carries the proof to the old hub in its `Hello`.
    It is also for machines that cannot find the new hub.

**As built (`AGORA-FIND1`).**
- **The hub.** `discovery::Responder` with `Config::find` keeps UDP 7446 bound while the hub runs. It answers FIND per the spec:
  rate limits first, the HMAC tag, a nonce answered once, the source as DISCO's, the reply at most the request's size, carrying
  the epoch. It answers DISCO only while the pairing switch is open. `agora hub run` gives `find` from the record in force, and
  none after a step down.
- **The machine.** After 60 s without a hub, then less often up to 10 minutes, the machine asks over IPv4 (`find_group`) and over
  IPv6 on each interface with a link-local address (`find_group6`, one nonce per interface, the hub offered at its address on the
  link the answer came in on), at once, through the program's finder `hub_find::set_finder` (`joincmd::find_group_hubs`). It
  fetches each answering hub's record with `hub_find::fetch_record` (TLS not trusted, the gated `GET`) and offers it to itself
  (`hub_record::offer`). A record taken is dialled at once.

**How the old hub learns** (agreed with agent-113 while planning P2/P3).

A machine that follows epoch E pins only the new CA, so its serving dial can never reach the old hub. The proof-only connection
(`hub_notify`) is the one place the CA set aside at the takeover (`ca.pem.before-E`) is read:
- **What it dials.** The addresses of the record before E (`hub-record.before`, kept when the takeover's record moved the pin), the
  link folder's own address from before the takeover (`url.before-E`, the address the machine most surely reached the old hub on,
  kept across a restart), and the link's URL. It uses a connector of its own, and the certificate names are checked as usual.
- **What it does there.** It sends its `Hello` with the record, reads at most one frame within 5 s, and closes. No `Resume`, no
  event and no command go over it, and nothing it hears is kept (not even the epoch reached). An old hub that lies about its epoch
  gains nothing.
- **How often.** The node checks at startup and roughly once a minute, whether or not it reaches the new hub.
  If TCP does not connect, or TLS verifies the old hub but the WebSocket handshake or first reply times out,
  retries at that address are due after 1, 2, 4 and then 5 minutes. The first due retry in a pass waits up to
  four additional seconds to spread the nodes' attempts. Other nonterminal outcomes keep the hour, including
  TLS failure or timeout (a different machine may have the old address). Addresses are tried one at a time.
  Redials share this schedule. Replacing the whole link starts a fresh schedule. These are minimum intervals.
- **When it stops.** It stops for good once the old hub closes with `hub.superseded`, or refuses the machine's certificate. That
  refusal is what an old hub does once the machine renewed at the new hub.
- **When the CA before goes.** `ca.pem.before-E` is deleted 90 days after it was set aside (logged), the same span the new hub takes
  the old certificates for, and `url.before-E` with it (removed first: the notify runs only while the CA before is kept, so a stop
  between the two is finished at its next pass). One that holds the epoch's own CA goes at once, logged: a node pinned the record twice
  before t-2260 and wrote the new CA over it, so it could never verify the old hub (t-4229).

The old hub learns in one of three ways:
- **NB's notify.** The new hub's own machine follows E with `agora node follow` right after the takeover, then tells the old hub.
- **A followed machine's notify.** Any machine that followed E (offered by the new hub, or found by FIND) tells it the same way.
- **The old hub's own step-down.** Once any of these reaches it, it offers the record to the epoch-1 machines still on it.

The window, stated plainly: a machine can reach the old hub with its old certificate only until it renews at the new hub (at once
on its first connection there). After that the old hub refuses its certificate, and only machines that have not renewed, or the
owner by hand, can tell it.

## 4. Partition tests (real processes, `agora-fake-agent`, Linux; a TCP proxy in the harness cuts links)

Every test asserts that the fake agent's pid and its output sequence never break, and that no node waits on a hub.

- **P1, kill and take over.** Setup: hub A with node NA; node N running a fake agent with a pending approval; machine B with node
  NB, the owner's terminal key and an export of A. Kill A; take over on B. Then:
  - N finds B (FIND and fetch), pins, renews and connects;
  - a window on B sees N and its agent and can answer the pending card, which the node checks;
  - a device revoked before the export stays revoked (it cannot sign on B).
- **P2, the old hub comes back.** Restart A after P1. Node N2, off during the takeover and still on epoch 1, dials A. A serves it
  (the bounded window) until N (epoch 2), which reaches A through the proxy, presents the record. A then steps down, offers the
  record to N2, and N2 follows B. A's `superseded-2.db` exists, and `agora hub record` on A says so.

  Change 4: before N's renewal on B, N is pointed at A (A restarted, not yet stepped down, answering `Welcome.hub_epoch` 1). N
  refuses A and stays on B.
- **P3, cut instead of kill.** The proxy cuts A↔B and A↔N; take over on B. N follows B, while N2 (reaching only A) stays on A, and
  both hubs serve: asserted. A board edit is made on A meanwhile. Heal the proxy: B's notify reaches A, A steps down, N2 follows B.
  The edit is in `superseded-2.db` and not on B.
- **P4, two takeovers at the same epoch** (B and C, different records): every node refuses both and keeps epoch 1. `agora status`
  shows the conflict. A takeover at epoch 3 resolves it.
- **P5, forged or unauthorised takeover:** a record signed by a non-owner, limited or revoked device, or with another group id. No
  node follows, and A does not step down on it.

  Change 1: an old-CA client certificate with a known, unrevoked serial but another key (minted with A's CA key) is refused by B,
  and so is one whose serial's key was never recorded. Change 2: a FIND with a wrong tag, and a record `GET` with a wrong tag or a
  reused nonce, get no answer and a 404.
- **P6, off the LAN:** `agora node follow FILE` on a node with discovery blocked.
- **Other systems:** discovery (multicast, the Windows firewall rule, macOS Local Network) and service start are asked of the Windows
  and macOS machines on the named commit, after Linux passes.

**As built (the partition tests).**

`crates/agora/tests/hub_takeover_partition.rs` runs real hubs and nodes over mTLS in one process, with `agora-fake-agent` as the
agent that must keep running:
- **P1.** A is stopped. B takes over from A's export. N is handed the record (as FIND and the fetch give it, end to end in
  `hub_find.rs`), follows it, reaches B with its certificate of A's CA, and renews at B (`url` follows).
- **P2/P3.** A comes back on its address while B serves N (both serve), and N2, away until then, is on A at epoch 1. N's proof-only
  notify makes A step down, A hands N2 the record, and N2 follows to B.
- **P3 over a literal cut** (`over_a_cut_with_the_old_hub_running_both_serve_until_the_link_heals`). A **keeps running**; a relay
  on N's path to A (A's record names that path) ends N's connections and drops new ones. B takes over and N follows to B. While the
  cut lasts both hubs serve: N's notify reaches nothing, A has not stepped down, and N2 is on A at epoch 1. When the link heals,
  N's next notify (an hour later by its schedule) reaches A, A steps down and hands N2 the record, and N2 follows to B. Without the
  cut the test fails at its first check (the notify reaches A at once).
- **P4/P5.**
  - A second record of the same epoch is a conflict, and one signed by a stranger is untrusted.
  - A FIND answer pointing at junk takes nothing.
  - A certificate minted with A's CA key for N2's real serial and another key is refused by B, which took N2's own.
- **P6.** `node_follow.rs`. The 90-day end of the old CA is shown with the clock injected (`Hub::previous_ca`, the notify's
  `pass`).
- **The agent.** It answers a prompt after every step.

## 5. Schema (additive; OK'd by agent-113 under the maintainer's standing approval of 2026-12-02)

1. `Hello.hub_record = 7` (`HubRecord`): the node's record, sent when it has one, so a hub behind can verify it and step down.
2. `HubAnnouncement.epoch` (next free field) and the discovery request `AGORA-FIND1`, specified in `pairing.md` beside
   `AGORA-DISCO1/2`: the prefix, a 16-byte nonce and `HMAC-SHA256(group_id, "agora-find1" || nonce)`, padded to 512 bytes.
   New fixtures: tag vectors.
3. No new message for the fetch: `GET /.well-known/agora/hub-record/<nonce>/<tag>` returns the existing `HubRecord`. A spec change,
   not a schema change; tag vectors as for FIND.
4. New error codes:
   - `hub.takeover_no_record`;
   - `hub.takeover_not_owner` (`device_id`);
   - `hub.takeover_other_group`;
   - `hub.takeover_serving`;
   - `hub.superseded` gains a param `name`, the new hub's name for the message (params are additive).

No change to `HubRecord` or to the signed bytes.

## 6. Decisions (agent-113, 2026-12-02)

- a. No dormant standby service in step 3; it moves to step 4, where replication needs it. **Agreed.**
- b. The CLI signs with the machine's terminal device key, owner-marked on nodes; a browser on B's panel later. **Agreed.**
- c. The record fetch over a `GET`, **gated by the group HMAC** (change 3).
- d. `AGORA-FIND1` without the pairing window, **carrying an HMAC tag, never the group id** (change 2).
- e. The old CA accepted for 90 days as a list of **(serial, key)** pairs (change 1), its pin kept only until renewal and only for the
  record's addresses, with epochs below the followed one always refused (change 4).
- f. A hub steps down only on proof (`Hello.hub_record`) and stays down across restarts until a higher-epoch takeover back.
  **Agreed.**
- g. "Apply again" for divergent work deferred to step 4. **Agreed.**
- B's notify is NB's ordinary `Hello` with `hub_record`: one proof path, no new endpoint (change 5).

## 7. Build order (each one commit; the node, hub and discovery ones reviewed before main)

1. The schema (with your OK).
2. Node: the epoch-bump rule, the new CA pinned alone (with `reconcile`), the epoch floor, renewal at once, the status line,
   `agora node follow`.
3. Hub: the takeover variant of publish, old-CA serial acceptance, `Hello.hub_record` and stepping down, the `GET` record endpoint.
4. `agora hub takeover`.
5. Discovery `AGORA-FIND1`, hub side and node side.
6. Partition tests P1 to P6.
7. Docs: ADR-0086's "Built" section, the threat model rows (T102 grows), and `docs/design/backup-restore.md`.
