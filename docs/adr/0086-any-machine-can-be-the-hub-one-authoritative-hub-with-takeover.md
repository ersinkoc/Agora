# 0086. Any machine can be the hub: one authoritative hub with takeover
Status: Accepted
Date: 2026-11-17

Accepted: 2026-11-19 (the maintainer's explicit message in the merger chat naming this ADR: "ADR-0086'yı kabul ediyorum"). The open questions' proposed answers stand.

Amends ADR-0056 decision 1 ("The hub stays single": the single authority stays, takeover is added). Touches ADR-0002, ADR-0065, ADR-0070,
ADR-0085 (Accepted), ADR-0020, ADR-0049, ADR-0054, ADR-0055, ADR-0075, ADR-0079 and the threat model.

Origin: the maintainer, in the Windows developer's session on 2026-11-17, relayed on branch `comms`
(`log/2026-11-17-0952-windows-maintainer-every-machine-a-hub.md`, replaced by `log/2026-11-17-1000-windows-maintainer-hub-decision-revised.md`).
The goal, in their words: "every machine can be both hub and node; whichever machine I open the GUI, web UI or TUI on, I must be able to run
AI agents on every node I can reach". Offered federation (a hub on every machine, connected), they did not choose it; after the trade-off was laid out
they chose **one hub plus takeover**. This ADR designs that choice.

## Context
- ADR-0056 already gives "any window on any machine reaches every node": `agora panel` (Amendment A) opens the hub's app on `127.0.0.1:<fixed port>`
  through the node's pinned-CA link. What is missing is the other half of the goal: the hub lives on one machine, and when that machine is off,
  asleep or gone, every window on every other machine shows nothing. Agents keep running (ADR-0002, ADR-0079) and events wait in the node buffers
  (ADR-0026), but nobody can see, approve or start anything.
- What the hub holds today (`crates/agora-hub`): `hub.db` (SQLite, `store.rs`): the append-only `events` log (`pos`, `producer`, `seq`), `producers`,
  `settings`, `enrollment_codes`, `devices` (certificate serials, revocation), `signin_codes`, `sessions`, `passkeys`, `users`, `grants`, `audit`
  (append-only by trigger, not a hash chain), `resyncs`, `user_devices`, `device_endorsements`, `device_revocations`, `metrics_tokens`; and beside it
  `ca.pem` and `ca.key` (`hubcli.rs`, `write_private`), the CA's private key in a 0600 file. The hub's server certificate is issued in memory at start.
  Projections (agents, terminals, boards, leases) are derived from the event log. A consistent online backup (`SqliteStore::backup_to`, `VACUUM INTO`),
  `verify` and `restore` exist and are drilled; a restore older than what nodes trimmed to is handled by ADR-0054/0055 resync.
- What a node holds: its own certificate and key, the hub address and pinned CA (`link/`, `HubLink` in `uplink_client.rs`), the trusted-devices file and
  remembered revocations (`device_trust.rs`), approval nonces and pending approvals (`grants.rs`, `approvals.rs`), and its unacknowledged event buffer
  (64 MiB by default). **The node, not the hub, verifies approvals** (ADR-0020): the hub relays.
- A node today dials one `wss://host:port` and checks the hub's server certificate against the one CA it pinned at enrolment. A browser's device key and
  sign-in belong to the page's origin (ADR-0048, ADR-0056 Amendment A); `agora panel` keeps that origin stable per machine (`127.0.0.1:<port>`).

## Decision
1. **Every machine has the hub role installed. Exactly one hub is authoritative at a time**, identified by a signed, numbered **hub record** (epoch).
   Nodes and clients follow only the highest epoch they have seen. There is no second master and no merge of two hubs' state (that is federation, rejected, see
   "Alternatives").
2. **The other hub-capable machines are standbys**: dormant, serving nothing, receiving the hub's state continuously.
3. **A takeover is a signed approval by the owner** (ADR-0020), verified by nodes and standbys, which bumps the epoch. Manual first; automatic later, only on
   three or more hub-capable machines and only under a pre-signed owner grant (sections 4, 8).
4. **No CA private key is copied to any other machine.** A takeover rotates the CA: the new hub makes its own, and an owner-signed record moves every node's
   pin to it (section 3). The cost is real and stated there.
5. **Nodes and clients find the current hub from the record**, with LAN discovery as the fallback (section 5). Nobody is enrolled again.
6. **Agents never depend on any of it.** Nothing in this ADR is on an agent's execution path (ADR-0002); a takeover, a partition or a failed takeover stops
   no agent and no terminal, and no node waits for a hub.

## 1. What "the hub role installed everywhere" means
Option A (recommended): **a dormant hub service per machine.** `agora service install` (the front door, `servicecmd.rs`) registers a second supervised unit,
`agora-hub`, beside `agora-node`, started in `standby` mode. In standby it:
- listens on **no client port and no node port**; the only listener is a **loopback** takeover endpoint used by this machine's own `agora panel`;
- runs a replication client (section 2) toward the authoritative hub's address, over mTLS with a certificate of a new usage (`hub-standby`), issued by the hub
  when the owner adds the standby ("Allow this machine to take over", approved from an owner window, audited, ADR-0065 style);
- stores: its own `standby.db` (the replicated tables of section 2, never opened by a serving hub until promoted), the latest hub record, its **own** server key
  and certificate request material (generated locally, never shipped), and **nothing secret of the hub** (no CA key, no passkey private data: the hub holds
  only public keys; sessions are token hashes).
- Option B: install the role only on request (`agora hub standby enable`), not by default. Fewer idle processes, but "every machine can be a hub" is then a
  step the owner forgets before the hub dies. Recommended compromise: installed by `agora service install` on machines that are not the hub **only after the owner
  said "this machine may take over"** (it is a security grant, section 3, so it must not be silent), dormant otherwise.
- Option C: promote by starting the hub on demand from the node (no standby process). Rejected: no continuous state (RPO becomes the last backup).
Cost: one more supervised process per machine, a replication connection, a state copy that grows with the event log (the log is already bounded by the same
retention as the hub's own; to be measured in step 4), and the per-OS items in section 8.

## 2. State reaching the standby
**What must be copied** (everything in `hub.db`, none of it secret except where noted): the event log; `producers`; `settings`; `devices` (serials, revocations);
`users`, `grants`, `user_devices`, `device_endorsements`, `device_revocations`; `passkeys` (public keys and counters); `sessions` (hashes: a session survives a
takeover; shorter would sign every browser out, which is acceptable but not required); `audit`; `resyncs`; `enrollment_codes`, `signin_codes` (short lived: not
copied; pending ones die with the takeover); `metrics_tokens` (hashes). **Not copied: `ca.key`** (section 3), the old hub's server key, terminal bytes (never in the
store, ADR-0022).

**The rule: hub state is never copied as files, and never as the folder.** The hub directory holds `hub.db`, `hub.db-wal` and `hub.db-shm` (WAL mode) next to `ca.key`,
`ca.pem`, `server-cert.pem`, `token` and `listen`. A plain copy of `hub.db` while the hub runs is not a backup: the Windows developer measured a copy with `user_version 0`
(the schema was still in the WAL; under write load the gap is larger). Everything that reaches a standby, an export file or any other machine is made only by `VACUUM INTO`
or the online backup API (`SqliteStore::backup_to`), run from a second process while the hub runs (measured on Windows 11: `integrity_check` ok, `user_version` 12, 0.04 s).
**`ca.key` and `token` are excluded by construction, not by a filter on a copied folder:** the export is assembled from named tables (the list above) into a new database
file, so a file that is not in the list cannot enter it; there is no code path that reads the hub directory's other files for export, replication or the table feed; and a
test lists every file and table an export, an import and a feed message can carry and fails if `ca.key`, `token`, `server-cert.pem` or any private key appears (and
if an export from a hub directory seeded with a marker `ca.key` contains the marker). Where a standby stores the received state, `standby.db` is written through `write_private`
(owner-only mode on Unix, owner-only ACL on Windows).

Option A (recommended): **log shipping of the event log plus a small-table feed.**
- Events: the standby asks "everything after `pos` N" (the same resume the browser and the nodes use, `hub.rs` replay); the hub streams new events as stored.
- The other tables are small and mutable, so they are not log-shipped (that would need a change journal in every handler). A **table feed** ships a consistent
  snapshot of them (`VACUUM INTO` of a copy limited to those tables, the existing backup path) every 30 s and **immediately after any security-relevant change**
  (revocation, endorsement, enrolment, user or role change, device registration).
- **Semi-synchronous for what must not be lost:** while at least one standby is connected, the hub reports a revocation, a device removal or an approval decision
  to the owner as done only after one standby confirmed it (timeout 2 s, then it completes alone and records "not replicated" in the audit). Without a standby
  nothing changes from today.
- **Node acknowledgements follow replication.** While a standby is attached the hub acknowledges node events up to `min(committed, replicated)` (ADR-0026 acks
  let the node trim its buffer). So an event a node produced is always either on the standby or still in that node's buffer: **node-produced events lose nothing**
  in a takeover (cost: node buffers hold a little more, bounded by the replication lag; a stalled standby is detached after 60 s so it can never hold a node's
  buffer hostage, and the hub then says "no standby" in the window).
Option B: periodic snapshot only (every N minutes) plus the nodes' buffers. Simple, reuses `backup_to` only, but any hub-produced fact between snapshots and any
event a node already trimmed is lost; a revocation could come back. Acceptable as **step 1** (export/import), not as the end state.
Option C: SQLite-level replication of the whole file (WAL shipping). Rejected: ties the standby to the exact file format and page order, makes a schema migration a
fleet event, and ships the secrets-free and secret tables alike.

**What can be rebuilt from the nodes after a takeover** (ADR-0054/0055 resync facts): which machines exist and are online (the hub owns `NodeLink`, ADR-0070, rewritten
as nodes connect), every running agent and terminal and its state, pending approvals (node-held, section 6), each node's folders, the trusted devices and their
revocations (node-held, ADR-0061/0081), usage counters from the node's own files. **What is truly lost** with a standby that lagged: hub-produced events newer than
the standby's last pos (client-made board edits, task changes, chat messages the hub stored, approvals' audit rows, `NodeLink` history), within the RPO below.
Board and lease state are projections of hub-stored events (ADR-0039/0040): within the window they roll back, and ADR-0055 resync re-claims leases that running
agents hold; leases and tasks that existed only in the lost window are gone and are shown to the owner as such. This is to be proven by the drill of step 4, not
assumed.

**Numbers (to be validated by step 4's measurements, then fixed):**
- **RPO:** node-produced events 0; revocations, device removals and approval decisions 0 while a standby is attached; other hub-produced events at most **5 s**
  of log (a stream) and the small tables at most **30 s** (the feed). Without any standby: the last export, which is the owner's choice.
- **RTO (manual):** the owner's decision plus about **30 s**: the standby opens `standby.db` as `hub.db`, issues its CA and server certificate, publishes the record;
  nodes follow within one redial (their backoff is bounded, ADR-0070 silence deadline 25 s) so the window shows every machine within about **60 s** of the
  owner's click, minus machines that are themselves off. A node that was off follows when it returns, from its stored record.
- **RTO (automatic, section 4):** detection 90 s plus the same 60 s: about **2.5 minutes**. Shorter is possible and flaps on Wi-Fi and laptop sleep; not
  recommended.

## 3. The CA key
The hub's CA key is the trust root of every machine: whoever has it can issue a client certificate the hub accepts. A standby that can issue certificates
needs either that key or its own. Options, with what each does to the threat model:

| Option | Key on how many machines | What it costs |
| --- | --- | --- |
| A. Copy the key to each standby, sealed by the OS (DPAPI, Keychain, 0600 file) | all hub-capable machines, always online-readable | Simplest, nothing changes for nodes. Every machine that can become hub is a root-key theft target at all times; a compromised laptop mints enrolments for the whole fleet. Widens T3 and the "hub breach" row for every standby. |
| B. Copy it encrypted to a key the owner holds or derives (a passphrase, Argon2id/scrypt) | all, as ciphertext | The standby cannot use it until the owner types the passphrase at promotion: theft of the machine yields ciphertext. Needs a KDF dependency (a decision of its own, AGENTS.md) and a passphrase the owner must not lose; the owner's signed device key cannot decrypt it (a browser's non-extractable key signs but does not decrypt). Automatic takeover is impossible (a human types the passphrase). |
| C. Split it (2-of-3 threshold shares across the three machines) | no machine alone | No single machine holds the key at rest, but the live hub has it whole in memory; two machines together restore it. Real implementation cost (own GF(256) code or a dependency), shares must be refreshed when machines change, and a takeover needs two machines awake. Good fit for exactly three machines, awkward for 2 or 5. |
| D. A takeover CA signed by an offline root | root on none (owner keeps it offline), intermediates on hubs | Strongest chain, but nodes pin today's self-signed hub CA, so the first migration needs the same owner-signed re-pin as option E, plus the owner keeps and uses an offline root: an operational burden for a one-person setup. |
| E. **A new CA on every takeover, moved by an owner-signed record (recommended)** | exactly one (the serving hub's); never copied | The key never leaves the machine that made it. Cost: every takeover rotates the CA and certificates (below), and an automatic takeover needs a pre-signed grant. |

**Recommended: E.** How it works, with the pieces that already exist:
- Nodes already trust **the owner's devices** (`device_trust.rs`), independently of the hub, and verify their signatures. The hub record (section 4) is signed
  by such a device and carries the new CA certificate (public) and its fingerprint. A node verifies the signature against its trusted devices, then **adds** that CA to
  its pins (pinned set, not a single CA; `HubLink.ca_pem` already holds PEM text and the connector loads every certificate in it) and starts trusting the new hub's server certificate.
- A node must then hold a client certificate the new hub accepts. The new hub accepts, for a bounded transition (90 days, the certificate lifetime), client
  certificates of the **previous** CA **only if their serial is in the replicated `devices` table and not revoked**: the old CA is trusted as a list of known serials, not
  as an authority, so a stolen old CA key cannot mint new access. Each node, on its first connection to the new hub, renews through ADR-0085's `RenewRequest` over that
  authenticated link and receives a certificate of the new CA. ADR-0085 therefore becomes a dependency of this one (sequence in section 8).
- A node that is off during the takeover keeps working with its old certificate (still on the serial list) and follows when it returns; one that is off past the
  transition joins again with the owner's approval (ADR-0085 point 4).
- Browsers and the desktop app never see the CA (the loopback forwarder checks it), so they are unaffected.
- **Threat-model consequence:** the "secrets never leave the node" invariant is about agent and API secrets and is untouched; the hub's own CA key is the hub's business.
  Under E that key is on **one** machine at a time, not on every standby, which is the main reason to choose it. What E trades: (a) takeover needs an owner-signed record
  (also required by section 4 for fencing, so no extra step), (b) the hub record's signing device becomes the root of "who is the hub", so loss of **all** owner devices
  during a hub loss means re-enrolling (as today when the owner loses everything), and (c) a compromised standby holds the **replicated tables** (users, device public keys,
  audit, board data: metadata, no secrets) but not the key.
- If the maintainer prefers a simpler first release, **A is the fallback with an explicit, documented widening** of T3, not the recommendation.

## 4. How a takeover is decided; split-brain prevention
**The hub record.** A new, append-only message (schema change, so this ADR must be accepted first), `HubRecord`:
`{ hub_group_id, epoch, hub_name, addresses [ordered], ca_cert_pem, previous_epoch, previous_record_hash, issued_at_ms, signer_device_id, signature }`.
- `hub_group_id`: a random id created at first `hub run`; a record with another group id is from a different installation and is never followed.
- Signed by an **owner device key** (ADR-0020's device signing), over a fixed message built like `endorse_message` in `devices.rs`. Nodes, standbys and clients verify it
  against trusted devices (node-side `DeviceTrust`; hub-side the replicated `user_devices`). The hub itself cannot make a record.
- **What stops an attacker who takes a machine from claiming a higher epoch:** a machine alone cannot sign; only a trusted owner device can. An attacker with a standby
  machine can run its dormant hub and serve it, but no node follows it (no valid record), which is the same position as an attacker who stands up a rogue hub today.
  An attacker who has an owner device key can already approve anything (ADR-0020); a takeover is one more thing that key can do and is audited as such.
- Rules (nodes and clients): follow the **highest valid epoch seen**; ignore lower; two different valid records at the same epoch are **both refused** and shown to the
  owner as a conflict (the only tie-breaker is the owner); a record whose `previous_record_hash` does not chain to what the node saw is accepted only if its epoch is
  higher and it is owner-signed (a node that missed an epoch is not stuck). Nodes store the record next to the link state and keep it across restarts.

**Manual takeover first** (step 3): "Make this machine the hub", on the machine's own panel (the loopback takeover endpoint, section 1) or `agora hub takeover`.
The owner signs on a device (a browser or the desktop app via the panel, as for approvals). The standby verifies the signature against the owner devices it replicated
and, as a second check, this machine's own node trusted-devices file; it then opens its replica as `hub.db`, makes a CA (section 3), issues its server certificate for the
addresses in the record, bumps the epoch, signs-in the record and starts serving. **Who may promote:** an owner, from an owner device already trusted on that machine's node;
members and viewers never (ADR-0049). Every promotion is an audit row on the new hub and a notice in the window.

**Fencing the old hub.** Every node and client connection states the highest epoch it has seen (new field in the handshake messages, additive). A hub that is told
of a higher epoch than its own stops serving, marks itself superseded, drops to standby and replicates from the new hub; its divergent log suffix (events after the fork)
is **kept aside**, not merged (below). A node refuses a hub whose record has a lower epoch than its own.

**Partitions: what is possible.**
- *Two machines.* A standby cannot tell a dead hub from a cut link. No automatic takeover is safe; only the owner, by signing, breaks the tie. The owner is the quorum.
  Manual takeover in a partition is allowed and is exactly the case the fencing exists for. State plainly: until the old hub learns of the new epoch (any node or client that
  has seen both tells it), both can serve; nodes that have not seen the new record keep following the old hub. This is a bounded window the owner causes on purpose.
- *Three or more hub-capable machines (the maintainer has three).* A **hub lease**: the serving hub keeps serving only while it has heard from a majority of the
  hub-capable machines (itself included) within 60 s, measured on its own monotonic clock (not wall time; after the process is suspended and resumes, as ADR-0070 already
  detects, it re-checks before serving). A standby may propose automatic takeover only after **90 s** of silence from the hub *and* agreement of a majority of the others
  that the hub is unreachable *and* a **pre-signed grant** by the owner for this exact promotion (the owner signs once, e.g. every 30 days, "machine S may take over from
  hub H at epoch n+1 when a majority agrees"; the grant expires, is revocable, and is checked like any signature). With the 60 s lease shorter than the 90 s wait, the old
  hub in the minority has stepped down before the new one starts. This depends on clock rates, not clock agreement; a VM paused for longer than the margin is the known
  hole, and fencing by epoch is the second line. **Not recommended before the manual path has run in real use** (open question 1).
- Order of standbys (which one proposes first): by the owner's list in the record; a tie-break by the longest replicated pos, then the machine id.

**What the old hub did during the partition.** It may have accepted approvals, leases, board edits and chat. After demotion:
- **Approvals** already verified and acted on by a node are facts at that node (the node verified the signature; ADR-0020) and stay in that node's own log; the old hub's
  suffix keeps their audit rows in a read-only "superseded hub" section of the audit view. Approvals still pending or not yet acted on are **void**: the node, not the old
  hub, holds the request and the new hub gets it again (section 6).
- **Leases and board changes** made on the old hub after the fork are **void unless re-confirmed**: the new hub does not apply that suffix; the owner sees a list ("3 board
  changes and 2 leases were made on Linux after Mac became the hub") with "apply again" per item, which becomes an ordinary action on the new hub; leases are re-claimed by the
  agents that actually hold them through ADR-0055 resync, which is the fact source.
- The old suffix is kept for the owner as a file (`<hub dir>/superseded-<epoch>.db`) and removed only by the owner.

## 5. How nodes and clients find the current hub
- **Nodes.** The record holds an ordered list of addresses (a hub's LAN address(es), and a stable name if the owner has one: open question 3). A node tries the address of
  its stored record; on failure it tries the others; then LAN discovery (ADR-0065 `AGORA-DISCO1`: a **serving** hub answers, an owner-approved standby answers with
  "standby, not serving" so a node can tell the difference; a quiet hub is still invisible unless open for pairing, so for already-enrolled machines this adds a signed
  **"announce" reply that carries the record** instead of requiring pairing mode); every candidate must present a record with epoch at or above the node's and a
  valid signature, otherwise it is ignored. Redial uses the existing backoff (ADR-0070).
- **Server name.** A node checks the hub's certificate name against the address it dialed; the new hub's server certificate is issued with the record's addresses
  (`issue_server`, `ca.rs`), so a changed machine means a new certificate by the new CA, not a pin change by hand.
- **`agora panel`, the TUI, the desktop app.** They run on machines that have a node (or the standby), hence a stored record: they ask "who is the hub" the way a node
  does and point the loopback forwarder (`panelcmd.rs`, same fixed port) at the current one; when the epoch changes the forwarder reconnects, the page's WebSocket
  reconnects (existing "Retry now" and ADR-0070 silence deadlines). The browser's origin is `127.0.0.1:<port>` **on that machine, whichever hub is behind it**.
- **Honest answer on "sign in on any machine":** through `agora panel` the origin does not change across hubs, so the browser's device key stays valid: the key's
  public part is in the replicated `user_devices`, the session is a replicated token hash, so a takeover does not ask for a new sign-in. **A browser pointed directly at a hub's
  own address** (a machine without a node, or a bookmark) is a different origin per address: a new device and a new sign-in approved from a trusted device (ADR-0065), once per
  hub address. Passkeys bind to the relying-party id (`passkey.rs` `rp_id`, the host): they are per host name, so a passkey registered through one address does not exist on
  another; with a stable name (open question 3) they would survive, without it they do not. This is a limit, not hidden.

## 6. What a takeover does to what is running
- **In-flight approvals.** A pending request is held by the **node** (`approvals.rs`, minted id) and was only announced to the hub. After a takeover the node's resync
  announcement (ADR-0055) names its pending approvals; the new hub shows them as new cards. A card the owner signed but the old hub never relayed is simply not executed
  (the node saw no signature) and is asked again. **Replay protection is node-side** (the nonce and expiry checks in `grants.rs`, persisted per node), so a signature
  captured on the old hub cannot be replayed to a node via the new hub. Hub-held pieces (sign-in codes, pairing sessions, passkey challenges) are not replicated and
  are void; people retry. (To be verified in step 3: that the node re-announces pending approvals today; if not, step 3 adds it.)
- **Running agents.** Nothing. They never see the hub (ADR-0002, ADR-0079, ADR-0075).
- **Boards and leases.** From replicated hub events up to the RPO, plus ADR-0055 resync as the fact source: an agent that still holds a file keeps its lease; one
  that existed only in the lost window is shown as lost (section 2).
- **Terminal streams.** Clients resubscribe (the node keeps the terminal; the new hub fans out from the node's next frame); a hub never stored bytes.
- **Audit continuity.** The audit table is append-only by trigger but **not** a hash chain today; this ADR does not claim a chain exists. The takeover writes an audit row
  "hub takeover" (epoch, who signed, from which machine), and the superseded suffix is kept apart. If the maintainer wants proof of continuity, the hub's audit gains a
  hash chain (each row carrying the hash of the previous) as its own change before step 4; with it, a takeover row links the chain across the epoch. Without it, continuity is
  "append-only per hub, plus the takeover row".
- **Machines' "online" (ADR-0070).** The new hub writes `NodeLink` as nodes connect; machines it has not heard from show offline with "last seen" from the replica.

## Alternatives
- **Federation (a hub on every machine, connected).** The maintainer offered and did not choose it. It needs boards, leases, approvals and audit replicated and reconciled
  between live hubs (conflict rules for every one), the "hub cannot widen node policy" model redone (which hub's signature does a node accept for which scope), a new
  presence model (ADR-0070 assumes one owner of "online"), and an ADR-0002 rewrite: months of work and the largest risk surface. It buys what this does not: machines that are
  often disconnected from each other each keep a working hub, and **separate trust domains** (a team where nobody owns every machine). The maintainer's setup (three
  machines, one person, one LAN) needs neither.
- **A standby with no takeover (backup and restore only).** What exists in pieces today (`agora hub backup/restore`). Cheap and safe, but a human restores after the
  fact and the window is dark until then. It stays as step 1 of the plan and as the recovery when no standby exists.
- **What this choice does not give:** two machines usable as hubs at once; hub-level work while the machines are partitioned (a minority side has no hub, only its nodes
  and agents, as today when the hub is off); separate trust domains for teams; and, on two machines, automatic takeover.

## 8. Staged plan (small PRs, each useful alone)
Prerequisite: ADR-0085 (certificate renewal) accepted and built, because section 3's rotation uses its `RenewRequest`.
1. **State export and import.** `agora hub export` / `import`: the existing `backup_to` and `restore`, plus the small-table subset and an owner-passphrase-sealed file if secrets
   are included (none by default: `ca.key` and `token` are excluded by construction, section 2; the `--with-ca-key` switch is dropped, so no export can carry the key). Useful alone: a moved hub, a better backup. Tests: the restore drill
   (`store.rs` tests, `hub_link.rs`) extended with a second hub dir.
2. **The signed hub record and following.** Schema (`schema/agora/v1/`, golden fixtures, capability `hub.record`), signing helper beside `devices.rs` messages, node storage of
   the record, multiple pinned CAs, `known_epoch` in the handshakes, the fencing behaviour (a hub told of a higher epoch demotes). No takeover yet: one hub, epoch 1.
   Tests: records with bad signature, lower epoch, same-epoch conflict, unknown group id; a node follows a record to a second address with a real hub process.
3. **Manual takeover** (`agora hub takeover`, the panel's "Make this machine the hub"): standby mode of the service, import of the last export, CA rotation, record publication,
   node pending-approval re-announce if missing. **Partition tests with real processes** (the `agora-fake-agent` scenario style): start hub A, node N, standby B; kill A; take over on B;
   N and a client follow; restart A and show it demotes; cut the link between A and B instead of killing A and show both can serve until N sees epoch 2, then A demotes; an agent keeps
   running throughout (the key assertion); revocation not resurrected.
4. **Continuous replication:** event stream, table feed, semi-synchronous revocations, replication-aware acks, detach on stall. A **takeover drill** like the restore drill, run in
   CI with real processes: measure RPO and RTO and fail the job above the numbers in section 2.
5. **Automatic takeover (three or more hub-capable machines only):** pre-signed owner grant, hub lease, majority agreement, flapping tests (laptop sleep, Wi-Fi switch, paused process),
   off by default. **On Windows, this step ships only after ADR-0077's code signing (SignPath) is in place** (Amendment below): until then a Windows standby may be quarantined
   by Defender, and an automatic takeover would depend on a machine that can silently lose its binary.
- **Per OS** (each is `agora-platform` or `servicecmd.rs`, never `#[cfg(target_os)]` elsewhere): **Linux** a systemd **user** unit `agora-hub` beside `agora-node` (lingering as today);
  **macOS** a second LaunchAgent, and the **Local Network** permission prompt for the hub's listening port and for discovery (an unsigned or re-signed binary is asked again: ADR-0077 and the
  update path must keep the identity stable); **Windows** a second logon task `agora-hub`, the hub's data under `%LOCALAPPDATA%` with a private ACL for any file
  holding a key (`write_private`), and the three points below (measured on a real Windows 11 machine, after this ADR was first written: `log/2026-11-17-1101-windows-hub-measurements.md`,
  `log/2026-11-17-1137-windows-adr0086-windows-review.md` on branch `comms`). The Windows developer supplies the Windows part, as offered.
  - **Firewall: Agora creates and removes its own rule; it never relies on the Windows Security Alert prompt.** On the first listen the firewall creates "Query User" **Block** rules for the
    executable (TCP and UDP, any port) and waits for a person; answered "Allow" (measured: within 2 s, on a machine whose UAC elevates without prompting) they become allow-everything rules
    (any port, Public included); on a default UAC machine the hub stays blocked until someone answers. A takeover with nobody at the machine would wait on, or widen through, that prompt.
    So at the elevated, visible hub-capable step ("Allow this machine to take over", `agora service install`), **before the hub ever listens**, Agora creates one inbound rule scoped to
    **the hub's TCP port and the installed `agora.exe` path**, in the profile of the network the hub actually serves. It is **not** "scoped to the private profile": on the measured
    machine the LAN adapter is in the Public profile (common on home PCs that answered "no" to network discovery), and a Private-only rule leaves the hub unreachable there.
    `agora doctor` reports when the serving network is Public and the rule therefore includes Public, and suggests making that network Private. Uninstall (and the removal of the
    hub-capable grant) removes the rule; so does an update that moves the executable path, which recreates it. This is also why Agora owns the rule: answering the prompt over time left
    12 stale allow rules (Private and Public, any port) for dev builds in deleted worktrees on the measured machine. **A machine without the rule is not offered as a takeover target.**
  - **Defender.** The binary is **not** code-signed yet (ADR-0077 is not built). One run (0 detections in 39 minutes, one machine, non-excluded path) is not evidence that an unsigned
    listening executable is never flagged. ADR-0077's signing is a **prerequisite of shipping step 5 (automatic takeover) on Windows**; until then a Windows standby may be quarantined,
    and the manual takeover (steps 1 to 4) says so in `agora doctor` for Windows machines.
  - **State** reaches a Windows standby only as section 2 says (`VACUUM INTO` / backup API, never the folder; `ca.key` and `token` never carried).

## Built
Step 1 (state export and import), 2026-12-02: `agora hub export FILE` and `agora hub import FILE [--replace]` (`crates/agora/src/hubcli.rs`,
`agora_hub::store::{export_to, check_import, has_state}`). The export is a `VACUUM INTO` snapshot of the hub's database in which every
table not in `EXPORTED_TABLES` is emptied (with `secure_delete` on and the journal in memory, then `VACUUM`): the same allow-list as
assembling the named tables, since a table that is not listed leaves empty, and a test classifies every table `sqlite_master` lists
(SQLite's own included) as exported, emptied with a reason (`enrollment_codes`, `signin_codes`, and the planner's statistics
`sqlite_stat1`/`sqlite_stat3`/`sqlite_stat4`, whose samples can hold other tables' keys; the next `ANALYZE` rebuilds them) or SQLite's own
(`sqlite_sequence` only, kept so an event position is never given twice). It never reads the hub folder's other files; a real-process test seeds marker
`ca.key`, `token`, `server-cert.pem` and `ca.pem` files and shows that the export holds none of them and that export and import change none
of them. No secret is included, so no sealed form and no KDF dependency. Import refuses before any change: not a hub database, a schema
newer than the program, larger than 64 GiB, a hub answering from the folder, or a folder with state without `--replace` (then the current
database is kept as `hub.db.before-import-<UTC date-time>`). It never touches the CA: step 1 is the same hub moved with its `ca.pem` and
`ca.key` carried by hand (`docs/design/backup-restore.md`); into another CA every machine joins again, and rotation is step 3.

Step 2 (the signed hub record), built (M3.9; schema first): `docs/specs/protocol.md` "The hub record", threat model T102. Decided
with agent-113 under the maintainer's approval of 2026-12-02, within this ADR's section 4:
- **`serial` beside `epoch`.** The epoch counts takeovers (fencing compares it); the serial counts records of the same hub (its
  addresses or name changed), so an address change is not a takeover. Order is `(epoch, serial)`. `previous_epoch` is not carried: the
  previous record's hash links the chain.
- **No expiry, and `issued_at_ms` for display only.** Order, not time, decides; an expiry would cut machines off their hub while the
  owner is away, and a future-skew check would refuse a valid record from a device whose clock runs ahead (ADR-0085 Amendment A had to
  allow a day for certificates). Replay and rollback are stopped by the order and the pinned CA.
- **Revocation does not read the record's time.** A record arriving from a signer that is revoked now is refused whatever it says it was
  signed at (a revoked device could backdate one); a record already kept stays in force (it grants nothing by itself).
- **Only the owner's own devices sign.** Nodes mark the owner's devices in `trusted-devices.owners` beside the trusted-devices file
  (never on its lines: an older program skips a line with a word it does not know, so a put-back after a failed update or a downgrade
  would cost trust; review of 4de32d64c): from the hub's list of the owner's devices with the person's confirmation at the machine, or
  by hand at the machine. Not through an endorsement, whose signed bytes name no person. Another person's device trusted with
  `--include-others`, a project-limited device, or a device not marked (until the owner marks it with `agora node trust --from-hub`)
  cannot.
- **The first record is signed only from an explicit card** in the owner's window, never by a window on its own.
- **Built so far:** the schema (79b2ae99d); the hub (e7b7d7fec: group id, draft, publish checks, the record as a hub event shown to the
  owner's full window only, offers on publish and on connect, fencing that records a machine's claim of a newer epoch); the owner mark on
  machines (36b1fb35a); the machine's side (checks an offered record, keeps it in `<data>/hub-record`, states its epoch in its `Hello`,
  dials the record's addresses after its link's, `agora status`); the window's card that drafts and signs the record (25f5cc661);
  `agora hub record` (416e6339a). Step 2 is done. A hub that listens on loopback only drafts a record with no address (a record never
  carries a loopback address, and its host name is not reachable there), and the window offers no card until it listens on the
  network; a record already in force stays as it is (t-5296).
  For information (t-15663): on a machine the node, `agora node follow` and a join write `<data>/hub-record` and the files beside it,
  each under the lock `<data>/hub-record.lock` from its last look at the kept record to its last write; a takeover only reads it, under
  the same lock.

Step 3 (manual takeover), built (a6d071aef..879125d95, 2026-12-03; ea90af470 closes the old CA after its window): the design agreed with agent-113 on 2026-12-02 is `docs/design/hub-takeover.md`. It keeps this
ADR's choices (option E, fencing by epoch, manual only), and adds:
- no dormant standby service yet (step 4, where replication needs it);
- the CLI signs with the machine's terminal key;
- the old CA is accepted as a list of (serial, key) pairs;
- discovery and the record fetch are bound to the group id by an HMAC tag, never sent in clear;
- a hub steps down only on a machine's proof (`Hello.hub_record`) and stays down;
- "apply again" for divergent work waits for step 4.

Step 4 (continuous replication with a drill; built since, t-947, its last slice 4d-4 `19936886e`, 2026-12-04): design proposed in `docs/design/hub-replication.md` (2026-12-03). agent-113 agreed
to its feed format and to leaving "apply again" out; the standby's certificate and the audit hash chain first are Amendment B
(Accepted 2026-12-03, below), which also approves its schema. The measurements (its section 10) come first.

## Amendment (2026-11-17): the Windows measurements
After the first text, the Windows developer measured on a real Windows 11 machine (release 0.3.16, hub started non-elevated as a logon task would, 39 minutes) and reviewed section 8.
Four changes, applied in place above and listed here so the history is visible:
1. The firewall rule is scoped to the hub's TCP port and the installed `agora.exe` path in the profile of the network the hub serves, not "to the private profile" (section 8, Per OS).
2. The Windows Security Alert prompt is never relied on; Agora creates its own scoped rule before the hub first listens, removes it on uninstall, and a machine without it is not a takeover target.
3. Hub state is never copied as files or as the folder; `ca.key` and `token` are excluded by construction (section 2; step 1 loses `--with-ca-key`).
4. "The binary is code-signed" was not true and is removed; ADR-0077 signing is a prerequisite of step 5 on Windows.

## Amendment B. The standby's certificate, and the audit hash chain first (step 4)

Status: Accepted, the standby grant (no new certificate usage) (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K7)
Date: 2026-12-03

Proposed by agent-86 with agent-113's technical agreement, from step 4's design (`docs/design/hub-replication.md`, decisions 1 and 4).
The maintainer decides; until then step 4 builds nothing that depends on it (its measurements come first).

**What changes.**
1. Section 1: a standby is **not** given a certificate of a new usage (`hub-standby`). It authenticates with its machine's own node
   certificate (enrolled under ADR-0015, renewed under ADR-0085, ended by the machine's revocation), and the hub serves replication only
   to a machine that holds an **owner-signed standby grant**: signed by one of the owner's own devices exactly as the hub record is
   (`trusted-devices.owners` on machines, the owner's devices on the hub), kept by the hub as a hub event and in its settings, audited,
   and withdrawn by an owner-signed withdrawal, on which the standby deletes its copy.
   **Built** (t-947 slice 2): `StandbyGrant` (one message, `allowed` true or false, the next serial per machine), drafted by the hub,
   signed by the owner's device, checked and kept by the hub (`StandbyGrantDraft`/`StandbyGrantSet`, `hub.standby.v1`, event 120,
   `NodeSnapshot.standby_grant`), `agora hub standby allow|withdraw|list`. A grant is in force only while its signer is still one of
   the owner's own devices that is not revoked and the machine has held a certificate without a gap since the hub took it: removing the
   signing device ends it, and so does revoking the machine. A grant is one event of the hub's log, its only copy. The replication
   server checks that each time it serves and stops serving a standby whose grant is not in force (t-947 slice 4b). The standby
   deletes its copy only on a verified signed withdrawal: the owner's withdrawal of its grant, checked against its own machine's owner
   devices and not older than the grants it has seen; any other refusal, its machine's revocation included, stops it and keeps the copy,
   marked, for the owner to remove by hand (t-947 slice 4c1; agent-113's decision under the maintainer's blanket approval, so that a
   hostile or old hub cannot wipe every standby's copy; it narrows the accepted "deletes its copy" on a withdrawal, never widens it).
   Spec: docs/specs/protocol.md "The standby grant"; threat model T109.
2. Section 9, open question 7 (an audit hash chain, answered "yes, before step 4"): it is built **first**, as its own change, before
   any replication code, so a takeover row links the chain across the epoch and step 4's drill checks it. Its exact shape (the fields
   covered, and how the one allowed change of a row's outcome from `sent` is covered) is decided in that change, reviewed before main.
   **Built** (schema 26, t-947 slice 1): every row and its one outcome change are links of one chain in the append-only table
   `audit_chain` (a row link covers every column, with the outcome and signer it was linked with; an outcome link covers the new ones),
   format and limits in `crates/agora-hub/src/audit_chain.rs` and threat-model T108; `agora hub audit verify [SEQ:HEX]` checks it.
3. Section 2's numbers, from step 4's measurements (`docs/design/hub-replication.md` section 10: blackview's live hub read only, 46 MB
   after 21.5 days, peak 30 events a second; a standby applies 12,000 a second; a feed round costs under 1 ms once `audit` goes by its
   tail): RPO for node-produced events **0**, and for revocations, device removals and approval decisions **0** while a standby is
   attached (2 s wait), unchanged; other hub-produced events at most **5 s**, unchanged (expected under 1 s); the small tables at most
   **5 s** instead of 30 s (the feed runs every 5 s, and at once after a security change; note 2026-12-04: every 4 s since t-947 4f,
   2664d1985, so a change plus its transfer lands within the 5 s, which the drill measured at p99 3.8 s); a new standby's first
   copy under **10 s** for
   a hub ten times blackview's; RTO (manual) about **60 s** and detach after **60 s**, unchanged until step 4's drill measures them.

**Why.** A new certificate usage would add a second enrolment, renewal and revocation path for a machine that is already enrolled,
with nothing gained: what authorises a standby is the owner's decision, and the grant carries that decision signed by the owner, not by
the hub. Revoking the machine still ends everything at once. The chain first makes "continuity across an epoch" something the drill can
prove rather than claim.

The numbers (change 3) follow from what was measured; the feed can run every 5 s because, without the audit, a round is a few
small tables. (Note 2026-12-04: the drill found every 5 s gave a p99 just over 5 s under load, so the period is 4 s, at about one
clock tick of hub CPU; see `docs/design/hub-replication.md` section 10.)

**What stays.** A standby exists only by the owner's **explicit** grant, never silently and never by default (section 1, open question
6); the grant is visible on the machine's card, audited, and withdrawable at any time; no CA key and no secret reaches a standby
(sections 2 and 3); the takeover is still signed by the owner (section 4). The schema for step 4 (standby grant and replication
messages, `docs/design/hub-replication.md` section 5) is additive and follows this amendment.

## Amendment C. The hub CLI's direct writers wait for the standby (step 4)

Status: Accepted (the maintainer, 2026-12-05, to agent-191: "adr lere önerdiğin her şeye katılıyorum", option (a))
Date: 2026-12-04

Proposed by mac/agent-40 with agent-113's technical agreement (t-947 4d-3 follow-up, threat model T109 "Not covered"). The maintainer
decided it on 2026-12-05 (the status below). It added two protocol messages; built in `821e212e6` (2026-12-05, t-2320).

**The gap.** Semi-synchronous completion (t-947 4d-3) makes a revocation, the standby grant and an approval decision wait, at most 2 s,
until an attached standby holds them. Six owner commands on the hub's machine do not go through the hub: `agora hub user
add|role|remove`, `agora hub user grant|revoke` and `agora hub devices forget` write `hub.db` themselves. A standby gets their change at
the next feed round (every 4 s), and the command does not wait, so a hub that dies within that round can come back on the standby
without it: a person removed, a role lowered or a device forgotten would be back.

**What changes.**
1. After its write is committed, each of the six commands asks the running hub, if there is one, to flush and wait:
   `StandbyFlush { action }`, answered by `StandbyFlushResult { outcome }`. The hub does what `server::replica::after_standby` does: it
   asks every standby for a round (`Replication::flush`, its generation taken after the request came, so after the commit), reads the
   log's position, and waits at most `COMPLETION_WAIT` (2 s) for a standby to hold both. A round carries the small tables, so the rows
   the command wrote are covered.
2. `outcome` is `REPLICATED` (a standby holds it), `NO_STANDBY` (none attached; nothing to wait for) or `NOT_REPLICATED` (none held it
   within 2 s). On `NOT_REPLICATED` the hub audits `standby.not_replicated[action=cli.<action>]` once an hour per action, as it does
   for its own commands.
3. `action` is an enum (`USER_ADD`, `USER_ROLE`, `USER_REMOVE`, `USER_GRANT`, `USER_REVOKE`, `DEVICE_FORGET`), never text from the
   client, so nothing a caller sends reaches the audit's action name. An unknown value is refused (`protocol.invalid_message`).
4. The hub takes `StandbyFlush` only from the owner of the whole hub; a member, a viewer or a scoped owner gets `auth.forbidden`. It
   changes nothing and costs at most one feed round and a 2 s wait, so it has no rate of its own.
5. The command finds and signs in to the running hub as `agora pair` does: the address from `<hub dir>/listen` (dialled on loopback
   when the hub bound every address), `<hub dir>/ca.pem` as the pin, and the scripts' token `<hub dir>/token`, each read as a regular
   file of bounded size, never through a link. No new port and no new listener; no sign-in code and no session per run. Only the user
   who owns the hub's folder can read the token.
6. What the person sees (Fluent, every locale): one line per outcome, and the exit code stays 0 in every case, since the change is
   committed. With no running hub (no `listen` file, or the connection refused) it writes as today and says nothing waited: the
   standby gets the change once the hub runs and feeds it. A hub that answers but is not this one (the pin does not match) or refuses
   the token is never reported as "not running": the command warns with the reason, and the change still stands.

**Messages** (additive; numbers reserved by agent-113, 2026-12-04): `CommandRequest.standby_flush = 184` and
`CommandOk.standby_flush_result = 82`; `StandbyFlush { StandbyFlushAction action = 1; }`, `StandbyFlushResult {
StandbyFlushOutcome outcome = 1; }`, each enum with an `UNSPECIFIED = 0` that the hub refuses. Answered by the hub itself, never sent
to a node; under the capability `hub.standby.v1` it already has.

**Not covered, stated.** The window between the command's commit and the hub's flush: a hub that dies after the commit and before the
request reaches it has not fed the change, and the command then reports that it could not reach the hub. That window is the command's
own sign-in and request on loopback, well under the 4 s it is today.

**Tests.** The hub's handler gives each outcome (a standby held with `hold_for_test`, one that never acknowledges, none), audits only
on `NOT_REPLICATED` and once an hour, and refuses a member, a viewer, a scoped owner and an unknown action; golden fixtures for the
new messages; `crates/agora/tests/hub_standby.rs`: with an attached standby, `hub user add`, `hub user role` and `hub devices forget`
return with the standby's copy already holding the change (no feed round waited for), a stopped standby gives `NOT_REPLICATED` within
about 2 s and its audit row, no running hub gives the note and exit 0, and a wrong token gives the warning with the write kept.

**Threat model.** T109's "Not covered" sentence becomes covered, with the window above as what remains.

**Built** (t-2320): the schema and the hub's handler (821e212e6, `server/commands.rs` `standby_flush`), and the six writers
(`crates/agora/src/hubcli/standbyflush.rs`, called by `hub_user` after an add, role, remove, grant or revoke that went through and by
`hub devices forget`). Besides the outcomes above it tells apart a folder with no token or certificate, a hub whose certificate does not
match `ca.pem`, a refused token and an older hub that does not know the command (it refuses a request without a command), each in its
own words; the exit code stays the write's. Tests: `hubcli/standbyflush.rs`, `crates/agora/tests/hub_standby.rs`
`the_direct_writers_say_whether_a_standby_holds_the_change` (no standby, a refused token, a stopped hub), and
`hub_takeover_standby.rs` (an attached standby: `hub user add` and `hub user role` return with the copy already holding the change).

## Amendment D. The standby proves the hub continues its copy, and learns the hub's head on the stream (step 4)

Status: Accepted (the maintainer, 2026-12-05, to agent-191: "adr lere önerdiğin her şeye katılıyorum", option (a))
Date: 2026-12-04

Proposed by linux/agent-86 with agent-113's technical agreement, after agent-182's replication audit (F2401 (ii), F2403 (a)). The
maintainer decided it on 2026-12-05 (the status below). It added two protocol fields and a capability; built in `225b8e05b` (phase 0) and `821e212e6` (the schema fields), 2026-12-05, t-2320.

**The gaps.**
1. *F2401 (ii).* A hub restored from an older export keeps its group and epoch, and continues a standby's copy whenever none of the
   copy's positions is ahead of its own. The positions between the export and the copy's end then hold events the restored hub never
   had, and the restored hub's own events at those positions never reach the copy; a takeover from it answers a machine's resend of such
   an event as a duplicate. 057f6a487 (part (i)) makes the copy refuse a hub whose audit chain diverges from its own, but a restored hub
   that wrote only events (no audit link past the copy's chain) is not caught (agent-182's f2401 still reproduces).
2. *F2403 (a).* The standby learns the hub's head only from `ReplicaWelcome`, so a copy following live passes that head within seconds,
   and how far behind it is can never be proven. 495c64263 (the interim) reports the lag as a lower bound only, and an unattended
   takeover needs `--accept-unknown-lag`.

**What changes.**
1. **The copy proves the hub continues it.** `ReplicaHello.last_event_hash = 8` (bytes): SHA-256 over the domain
   `agora-replica-last-event-v1`, then `after_pos`, the event's producer (length-prefixed), seq, `at_ms` and stored payload, of the
   event the copy holds at `after_pos` (empty when it holds none). The hub computes the same over its own event at that position. It
   continues the copy only when they are equal; otherwise (another event there, no event there, or one retention removed) the copy
   is not a prefix of the hub's log and gets a snapshot, as a copy ahead of the hub does today. The hash covers the producer and seq
   with the payload, so no separate (pos, producer, seq) triple is needed: field 9, reserved as a spare, stays unused.
   *Clarified 2026-12-05 by agent-191 under the maintainer's acceptance (agent-193's finding):* "stored payload" is the payload in
   the form the stream carries it, the stored event decoded with `producer_id`, `seq` and `at_ms` set from the log's columns and
   encoded again (`agora_hub::replica::stream_event`), on both sides. The hub stores what a machine sent (fields this build does not
   know, a payload that does not decode, another time than the column), and the standby stores the stream's re-encoding, so the bytes
   of one same event can differ between the two; hashed raw, every such copy would be refused and sent a snapshot at each connection.
   One case still differs, safely: a hub of a newer build streams a field the standby's build does not know, which the standby drops
   when it re-encodes, so such a copy gets a snapshot at each connection until the standby is updated. The form is deterministic only
   while no `map` field is reachable from `Event` (prost encodes a map in no fixed order); `crates/agora-protocol/tests/event_no_map.rs`
   keeps it so.
2. **The hub's head comes with the events.** `ReplicaEvents.head_pos = 2`: the hub's last position when it read that page (at least
   the page's last position). The standby keeps it with when it arrived (the `head` file, as the welcome's head is kept today). With
   the stream sending each write promptly, the copy's lag at its last contact is `head_pos - committed`, exact up to the stream's
   latency (target 5 s). The writes that latency holds are what section 8 already counts as lost. An idle hub sends nothing, and the last
   head stays exact. `ReplicaTable.head_pos = 10` (reserved) is not used: the head concerns events, and the events frames already
   carry it whenever there are any; the reservation can be released.
3. **Who checks and who sends: a capability.** Both sides offer `hub.replica.head.v1` in `Hello`. Only when both agreed does the hub
   check `last_event_hash` and send `head_pos`, and does the standby record in its files that this run's head came on the stream. A
   proto3 `head_pos` of 0 cannot tell "absent" from "position 0", so the agreement, not the field, says the head is carried.
4. **Old peers.** An old standby sends no hash and does not offer the capability: the hub continues its copy as today (it cannot check)
   and sends no head; the old standby keeps today's behaviour. An old hub ignores field 8 and offers no capability: the new standby
   keeps 495c64263's interim (a lower bound, `--accept-unknown-lag`) for runs against it. Append-only: no field changes meaning.
5. **The takeover.** For a copy whose last run had the head on the stream, the lag is known (`head_pos - committed` at its last
   contact): `--max-behind-positions N` is again a bound that lets a takeover through, and `--accept-unknown-lag` does nothing for it.
   For a copy of a run without it (an old hub, or no run all along since), the interim stays. Once every supported hub has the
   capability, the flag goes away.

**Not covered, stated.** A restored hub whose event at the copy's last position happens to be byte-identical (the same machine's same
event) continues the copy rightly, since up to there the logs are the same. A copy that never connected after the hub was restored
holds no claim to check. The stream's latency stays the lag a takeover can lose.

**Tests.** The hub refuses to continue a copy whose last event differs (agent-182's f2401 with the capability: welcome `snapshot =
true`, and the copy ends equal to the restored hub's log) and continues one whose hash matches; an old standby without the hash is
continued as today. Each events frame carries `head_pos` at least its last position. A standby against an old hub keeps the interim. A
takeover from a copy whose head came on the stream passes `--max-behind-positions` without `--accept-unknown-lag`. Golden fixtures for
the two fields; `scripts/check-schema.sh`.

**Threat model.** T109's statement that the standby's chain verifies as the hub's extends to the log: a standby continues only a hub
that proves the copy's last event is its own.

**Built** (t-2320): the takeover's reading of the head (phase 0, 225b8e05b: `standbyrun.rs` takes the lag as known only for a run
alive since the head came on the stream), the schema (821e212e6), and step D: both sides offer `hub.replica.head.v1`; the hub
(`server/replica.rs`) sends a snapshot to an agreeing copy whose `last_event_hash` is not its own hash at `after_pos` (or is empty
there) and puts its head, read once per page, in every events frame; the standby (`standby_client.rs`, `standby_copy.rs`) sends its
hash, marks the head as streamed only when the hub agreed, and keeps each frame's head once the frame is committed. Tests:
`server/replica/tests.rs` `a_copy_proves_its_last_event_and_the_events_carry_the_head`, `standby_client/tests.rs`
`a_copy_keeps_the_streamed_head_and_proves_its_last_event`.

## Amendment E. Automatic takeover with three or more machines (step 5)

Status: Accepted (the maintainer, 2026-12-06, to agent-191: "hepsine evet", every recommendation of t-3558's six questions)
Date: 2026-12-06

Planned by agent-188 (t-3558, [the plan](../reviews/2026-12-06-automatic-hub-takeover-plan.md)). Every recommendation was accepted, as
listed in `docs/backlog/decisions.md` (3e0eb580f). It adds protocol fields, messages, an error code and a capability. The exact text is
in [the schema supplement](../reviews/2026-12-06-auto-takeover-schema-supplement.md) (sha256 60ad11e5…), accepted 2026-12-07
(the maintainer, 2026-12-07, to agent-191: "1-5 evet", item 1). Nothing is built before the build order below allows it,
except test-only work. This amendment fills in section 4's automatic takeover within the six answers. Its three choices of how
(the takeover part under a second signature, no takeover part in an automatic
takeover's record, and 30 s more per candidate ahead) were agreed by agent-191 on 2026-12-06.

**Build order.** The `.proto` step waits for two things: the real manual takeover and back of answer 1 (planned right after
0.3.58), and a free schema slot (ADR-0161's comes first). Until then only test-only work, and work that needs no new field, is
built.

**2026-12-10, the gate moves (the maintainer to agent-224: "hub devri kağıt üstünde okeyse testlerle kanıtlandı ise ne gerek
var").** The build no longer waits for the real manual takeover and back: the `.proto` step and the runner are built now, each
proved by drills on disposable homes (partition, split brain refused, the old hub stepping down). Automatic takeover stays off on
every machine until the owner signs a record with a takeover part (section above), so building it changes nothing on the real
machines. Answer 1's real run moves from a build gate to a recommendation before the owner signs that first grant.

**What was decided (the answers).**
1. **The gate.** First, one real standby is granted and one manual takeover and back runs on the real machines, with the maintainer
   present. 2 to 6 are decided now so the schema is ready.
2. **Who signs epoch n+1 unattended.** The candidate standby's own owner key (its terminal device key, as the manual takeover signs),
   under an owner-signed auto-takeover grant.
3. **The member list and its order**, which both majorities count, are kept in the hub record.
4. **The vote** is a signed answer over UDP 7446, tagged with the group key, one per epoch.
5. **Windows** votes but is no candidate until ADR-0077 signing is live. The SignPath settings are not set in the repository
   (2026-12-06).
6. **A hub that loses its majority** stops serving until the majority is back (`hub.lease_lapsed`). This is off by default and is
   switched on by an owner-signed setting.

**How it is built within them.**
- **The grant and the list are one signed part of the record (answers 2, 3, 6).**
  - `HubRecord` gains:
    - `takeover_members`: the hub-capable machines other than the hub, in the owner's order, each marked as candidate or voter only;
    - `auto_takeover_until_ms`: when the permission ends; answer 6's switch, and ADR section 4's "expires";
    - `takeover_signature`: the same owner device's second signature, over `agora-hub-record-takeover-v1`, which covers the record's
      own signed bytes, the hub's machine, the list and the end;
    - `takeover_hub_node_id`: the hub's own machine, which is never a member (added 2026-12-07 after agora-ac's re-read: the v1
      record names no hub machine, so a voter could not check that rule otherwise). The record hash a vote names is the hash of the
      takeover signed bytes.
  - The record's first signature stays over `agora-hub-record-v1`, unchanged. A machine of an older build follows the record as
    before, and knows nothing of automatic takeover.
  - A record whose takeover part is missing, does not verify, or has ended means automatic takeover is off, on every machine. So
    stripping that part only turns it off, never on.
  - Listing a machine as a candidate in a record signed by the owner is the owner's grant for it (answer 2). Removing it is a new
    serial without it. The end is checked on each machine's own clock: a permission of days, never an order between records (section
    4's rule that order decides stays for the record itself).
  - Only a machine that holds a standby grant in force (Amendment B), and states `hub.auto_takeover.v1`, may be listed. The hub
    refuses a draft that lists another.
  - At least two members, so three machines with the hub. A Windows machine may be listed only as voter only until ADR-0077 signing
    is live (answer 5). The window and `agora hub record` show the list and the end. The owner signs the list and the end in the
    window, or from a terminal on the hub's machine with that machine's terminal key (`agora hub record --takeover`, built
    2026-12-11, t-6136); the hub checks both the same way.
- **The majority.**
  - The members plus the hub make `N`; a majority is `N / 2 + 1` (integer division).
  - **The hub lease (answer 6).** While its record's takeover part is in force, the serving hub counts itself and every member whose
    replication connection sent it a frame within the last 60 s, on its monotonic clock. Below a majority, it stops serving windows
    and machines with `hub.lease_lapsed`, as a hub that stepped down does, but it serves again once a majority is back, unless a newer
    epoch's proof came (then it stepped down for good, step 3).
  - After its process was suspended (the clock check of ADR-0070), the hub counts again before it serves anything.
  - Agents and nodes go on as with the hub off.
- **A candidate.**
  - It is a member marked as candidate whose own standby has not heard the hub for 90 s (no frame on its replication connection, by
    its monotonic clock), whose copy is not fenced, and whose kept record is the one the list came in.
  - It waits 30 s more for each candidate before it in the list. So the first reachable one asks first, and "the owner's list" is the
    order. ADR section 4's tie-break by replicated position is not needed, since the list has no ties.
  - It then sends a vote request to each member's addresses (its node's link host and the LAN, as `AGORA-FIND1` finds them) and counts
    the answers. Its own vote counts once. The request is signed with its node certificate's key (2026-12-07), so no other group
    member can spend the voters' one vote of an epoch in its name.
  - With a majority, it runs the manual takeover of `--from-standby` unattended:
    - the same refusals and the probe of the old hub (an answering old hub refuses);
    - a record of epoch n+1 signed by its owner key;
    - the votes it got audited with the takeover as `hub.takeover_auto[epoch=N]`.
  - The new record carries **no** takeover part. After an automatic takeover, automatic takeover is off until the owner signs a list
    again, so one owner sign-off allows one unattended takeover, never a chain.
- **A vote (answer 4).**
  - A member answers a request only when all of these hold:
    - it names this machine's group (the tag) and the epoch this machine follows;
    - it names a candidate of this machine's newest record, whose takeover part is in force;
    - it carries the same record hash;
    - this machine's own standby has not heard the hub for 90 s;
    - this machine has not voted for another candidate at that epoch.
  - The vote is kept on disk before the answer is sent, so a restart cannot vote twice. A machine answers the same candidate again
    with the same vote, but only while it still has not heard the hub. A member that hears the hub again counts toward the hub's
    lease, so it must never count toward a candidate at the same time.
  - A candidate counts only the answers to its current round of requests, never a vote from an earlier round.
  - The answer is signed with the machine's node certificate key. The candidate checks it against the certificate it carries and the
    serial and key hash its copy holds for that machine (`devices`). No new keys are needed.
  - A member that is not a candidate (voter only, or Windows) still votes.
  - Sizes and limits follow `AGORA-FIND1`:
    - the request is padded to 1200 bytes, and the answer is never larger than the request;
    - rate limits are per source and per machine, shared with FIND;
    - a nonce answered once is not answered again (the last 4096);
    - the answer goes only toward the source.
  - A standby listens on UDP 7446 for vote requests only, and only while its machine is listed in a takeover part in force. This
    narrows section 1's "listens on nothing" to that. On Windows the rule is the one section 8 creates for the hub's discovery port,
    made at the "Allow this machine to take over" step. macOS asks for Local Network once.
- **Why two hubs do not serve at once.**
  - A minority hub has stepped down after 60 s, and a candidate starts after 90 s plus its votes.
  - A machine votes once per epoch, so two candidates cannot both reach a majority of one list.
  - Fencing by epoch stays the second line, for a VM paused past the margin (the known hole).

**What stays.**
- The takeover is still signed by an owner's own device: a candidate's terminal key. A machine without one cannot be a candidate.
- No CA key moves (option E).
- Nodes follow records exactly as in step 2. Nothing changes for them, since an automatic takeover's record is an ordinary one.
- Two machines never take over automatically.
- Windows ships as a candidate only after ADR-0077.

**Threat model.**
- T103 grows. A candidate holding an owner key enforces the conditions itself; it could already take over by hand. A vote is tagged,
  nonce-bound, signed by an enrolled machine's key, given once per epoch, and counted only from the record's list.
- A request reveals to someone on the LAN who sees it the epoch number, the candidate's node id and the record hash. The FIND tag
  scheme keeps it from anyone without the group key: they get no answer.
- Stated: a VM paused past the margin is caught by the epoch fencing, not the lease.

**Tests.** The plan's drill A1 to A7 (`crates/agora/tests/takeover_auto_drill.rs`), the vote's refusals, the lease's count after a
suspend, and golden fixtures for every new field and message. The real-machine check of answer 1 comes first.

**Build status (2026-12-13, t-6778).** S1 to S6b are on main (`e58c98118`, `b6f726dcf`, `7a94ff0a7`, `26d5fbfb9`, `d4aee8f77`, `07bc420dc`, `a18c64988`, `9cce5b8ac`, `62b6251c7`, `12119e003`), with the owner's switch in the web window (`apps/web/src/components/AutoTakeover.tsx`). S6c waits for the drill. The drill file `crates/agora/tests/takeover_auto_drill.rs` exists since `d9f3c72ff` (S8, t-6793), with A1 (a killed hub is taken over by exactly one standby); A2 to A7 are not written yet.

**Drills on real processes (S8, 2026-12-13, t-6793).** `crates/agora/tests/takeover_auto_drill.rs` runs a hub, three nodes and two
standbys as real processes on loopback, and `vote_port_os.rs` checks the operating system's side of UDP 7446. The drills run on a standby
that states the capability **by a test seam** (`--features test-seams`: the vote port, where a candidate asks, the standby's clock
speed, and the capability word; a default build has none of them, which `strings` on the binary and two tests show), at a standby clock
30 times faster, so **they are not evidence for S6c**. **A1 is built**: the hub killed, the first standby on the owner's list takes
over within seconds and the other does not, and the new hub's audit holds `hub.takeover[epoch=2]` and
`hub.takeover_auto[epoch=2,voters=desk+laptop]`. A3, A4, A6 and A7 are proved where their rules live (`agora_core::auto_takeover`'s
tests, the vote book, the every-assignment majority test, and `standbyrun`'s `a_candidate_asks_only_when_its_takeover_would_pass`), and the
file's header says so. **A5 is built** and found that a paused hub is not taken over (`docs/backlog/follow-ups.md`). **A2 is built for
what one host can show** (t-13881, 2026-12-23): on the real clocks, behind a loopback relay that is cut, the hub stops serving by its
lease before a standby may ask for votes, and serves again when the link is back. The takeover while the old hub lives needs two hosts:
on one host the old hub goes on answering at the machine's own addresses and its port is taken. After an automatic takeover only the winner's node is
connected to the new hub: the others follow the record by the owner's `agora node follow` with the fingerprint check (runbook 3.4), as
after a manual takeover; the real run showed blackview's and desk's nodes staying down for 30 s.

## 9. Open questions, with the proposed answer
1. **Automatic or manual takeover first?** Manual first (steps 1 to 4); automatic (step 5) only after the manual path has run for a release and only with three machines.
2. **Who may promote?** An owner, signing from a device already trusted on that machine; never a member or viewer.
3. **Hub address strategy: a stable name?** Optional but recommended: a name the owner controls (a LAN name or DNS name that moves with the hub) in the record's address list;
   the record's address list is authoritative and the name is one entry. Without it everything works through the record and `agora panel`, but direct-to-address browsers and passkeys
   are per hub (section 5).
4. **Is the CA key copied?** No (option E). Fallback option A only if the owner asks for simplicity, recorded as a widening of T3.
5. **How many standbys?** As many as machines the owner marks; replication is per standby. Recommended: one or two; automatic takeover needs a majority of the three hub-capable machines.
6. **Standby on every machine by default?** No: installed on request ("Allow this machine to take over"), because it is a security grant; `agora service install` offers it.
7. **Audit hash chain?** Yes, as its own small change before step 4, so continuity across an epoch is provable.
8. **Do sessions survive a takeover?** Yes (replicated hashes); on loss of the replica's last 30 s the person signs in again.
9. **Epoch conflict at the same number?** Refuse both, ask the owner (section 4).
10. **Does a superseded hub's divergent work ever merge automatically?** No: void unless the owner re-confirms each item.
11. **Retention of the replicated log on a standby?** Same as the hub's; measured in step 4.

## Threat-model impact (added to `docs/security/threat-model.md` as T102, T103 and T109)
- New rows: a standby machine is stolen or compromised (it holds the replicated tables, never the CA key under option E); a forged or replayed hub record (owner-signed, epoch-ordered,
  group-bound); an attacker serving a rogue hub (no valid record, no follower); a fork after a partition (fencing and void-unless-confirmed); a stolen owner device key can sign a takeover (it can
  already sign approvals; audited; revocable at once through the existing device revocation, which the standby honours).
- Unchanged: the hub cannot widen node policy (ADR-0020); nodes verify every approval; mesh messages stay untrusted; terminal bytes stay out of the store; agents' secrets stay on nodes.

## Consequences
- Adds: a hub record message and a handshake field (additive), a standby mode of the hub service, a replication stream and feed, a takeover command, certificate rotation by owner-signed
  record, per-OS service work. Requires ADR-0085 first and amends ADR-0056 decision 1 and the architecture document (the "hub stays single" statement becomes "one authoritative hub, any
  machine may take over") when accepted.
- Risks, stated: replication and fencing are the parts that are hard to get right and are only trusted after the partition tests of steps 3 and 4 pass in CI on all three operating systems; two
  machines cannot be made automatic safely; a long VM pause defeats the lease (fencing is the backstop); losing every owner device and the hub together is a re-enrolment.

## Status of the build (2026-12-13, t-6778)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- The Consequences' "amends ADR-0056 decision 1" is not recorded in ADR-0056, which carries no "amended by ADR-0086" note (ADR-0056 is in the 0036-0070 sweep, t-6777).

## Amendment F. Keep the hub role after a manual takeover

Status: Accepted (the maintainer, 2026-12-25, decisions row 24)
Date: 2026-12-22

A replacement that joined as a node still has only that role after a manual takeover from an export or a standby copy.
The signed record survives a restart. The foreground hub exits with its terminal or on shutdown, and starting the configured
roles then leaves the machine waiting for a hub. Automatic takeover already saves the hub role under Amendment E.

### Proposed choice

1. At manual takeover, show the replacement machine, hub folder, listener and existing startup settings. Ask the local
   owner separately whether this machine should run the hub from now on. Default to no, including without a terminal.
   The existing confirmation of the old machine's name or `--yes` covers the takeover alone. A no leaves the foreground
   startup instructions in force.
2. On yes, only after the new signed record is committed, atomically save the hub role once in `machine.toml`, the absolute
   `hub_dir`, the confirmed `hub_listen` and the confirmed hub names. Keep the node, its projects and unrelated preferences.
   Retire the promoted standby as today. Refuse to replace an unrelated hub configuration or service. Show any conflict
   before confirmation.
3. Start the configured hub and verify its record and listener. Follow the signed record locally. Use an existing opt-in
   to login services for this installation only. Otherwise explain that the role starts with `agora` and ask separately
   before registering login startup. Report each failed step and give the foreground recovery command for that folder.
   Retrying startup must reuse the committed record without signing another epoch.

### Returning the old machine to service

Keep the previous hub stopped while it learns the newer signed record. A machine that has seen a higher epoch must refuse
to serve the older one on every restart. Remove its superseded hub startup entry and role, preserve its data and node
settings, and have it follow the replacement. To move back, first bring its copy up to date, stop the replacement hub
and perform a fresh signed takeover to a higher epoch. Retire the replacement's hub startup in the same way.

A saved role grants no authority to reuse another machine's identity or to override fencing. Never start the same signed
hub identity on two machines. The partition limit in section 4 remains. A disconnected old hub can still serve its own
earlier epoch until it learns of the takeover. Test reconnection and restart on both sides, a failed role write, a service
conflict, refusal of the extra prompt, unattended takeover and a move back before shipping this change.

### As built: the replacement machine (t-15509, 2026-12-25)

`crates/agora/src/takeoverkeep.rs`, for `--from EXPORT` and `--from-standby`.

- **When it is asked.** Only at a terminal, only for a takeover typed by hand, and only after the signed record is in force and its file
  written. Without a terminal, with `--yes` and in an automatic takeover nothing new is asked or said. Nor in a first step past a newer
  hub that is lost (an export older than the record this machine follows): machines refuse that record, so its hub is not to be started. Enter, any other word, three
  answers that came too fast and a terminal that went away are a no. A no saves and starts nothing and ends with the words of before.
- **What the machine's settings mean.** No hub role: asked. The hub role on this folder and this address: nothing to ask, `agora` starts
  it. The hub role on this folder with another address: asked, and a yes saves the takeover's address, since that is what the record
  names. The hub role on another folder, a hub login service that starts another folder or that Agora did not write, and a
  `machine.toml` that cannot be read: a conflict, named before the old hub's name is typed, and not asked.
- **The names saved** are the ones given with `--name`, which are the ones the record was signed with, so the hub that starts carries the
  record's addresses. Names an earlier hub role of the same folder had are not kept.
- **A yes** saves `machine.toml` once (with `--from-standby` the standby role goes in the same write), starts the hub, and has this
  machine's node follow the record. The steps are the automatic takeover's (`takeoverkeep::serve`). The login service is used when one
  that starts this folder is registered for any role; otherwise Agora's own supervisor starts it, and the first run's question about
  starting at login comes once more. A service that was registered already starts nothing by itself, so in both kinds of takeover the
  supervisor starts the hub when no login service has after 10 s. The hub counts as started when it answers at its address with this folder's certificate and the
  record in force there is the signed epoch.
- **A step that fails** is named, with the command that runs this folder's hub in a terminal. Nothing is signed again: `agora`, or that
  command, starts the hub on the record that is there.

### As built: the machine that was taken over (t-15509, 2026-12-25)

- `agora` at a terminal, on a machine whose hub stepped down and whose own node follows that record or a newer one of the same Agora (kept,
  and its certificate authority pinned), asks once per takeover whether to stop starting the hub there. No is the default; it is kept
  beside the hub's database (`hub-role-kept`, the epoch) and the question does not come again for that takeover.
- A yes takes away the hub's login service when it is this folder's, stops the hub and takes the role out of `machine.toml`. The hub's
  folder, the node, its projects and every other setting stay. When a step fails, the role stays and `agora` asks again.
- The fence does not depend on it: a hub that stepped down serves nothing after any restart, whatever the answer.
- Moving back is a new takeover on this machine. Into the old hub's folder it is refused, before anything is signed, while that hub runs
  and without `--replace`; both refusals say what to do. When the settings still name that folder and address nothing is asked, and
  `agora` starts the new hub; when the role was taken out, the first question comes again.

## Amendment G. After a takeover the boards catch up from the log

Status: Proposed
Date: 2026-12-27

Planned by ersins-macbook-air/agent-36 (t-15693), read by agent-305, and against the code by agent-38 and agent-69. Nothing of it
is built before the maintainer's decision. It needs no schema change.

**The gap.** A standby copy gets the hub's events within about 50 ms while the stream keeps up. The shared boards are rows of `settings`
and come with the next round of the table feed, up to about 5 s later. Section 2 says that boards roll back within that window. But the
log beside them does not roll back, so the new hub contradicts itself: a person's window is built from the log and shows a card as
claimed or reported, while agents and every change use the board, where it is not. A second agent can claim that card, the first one's
report is refused, and so is a person's Accept of the report they see. Since t-15684 a flow stops for its owner on such a board; agents
and people are not protected.

### Proposed choice

The new hub fills its boards from its own log, and marks what it could not get back. This replaces "within the window they roll back" in
section 2 for what the log holds.

1. **When.** At the hub's start after a takeover, before it takes its first connection. Until a board has its verdict (caught up, or
   cannot tell) no agent, person or flow reads or changes it, so nobody claims a card in between. The boards looked at are those of the
   copy together with the projects whose cards the log names: a board made in the last seconds may have no row in the copy at all. Such a
   board is made from its events when the log has all of them from its first card on, else it cannot tell.
2. **Which events.** Only the hub's own (producer `hub`), numbered after the board's `hub_seq` and up to the takeover's border. The
   border is the hub's last number in the copy. It is stored once for each takeover, under the takeover's epoch, before the new hub writes
   anything of its own. A start that was broken off goes on with the same border, so what the new hub wrote meanwhile, the takeover's
   record among it, never counts as something to catch up.
3. **What is applied,** in order, and nothing else: the card as each change states it (title, owner, done); its review (who reported, which
   report, who decided and when); its fields, archived and deleted included; its parent; its history, for the report's text. A lease, a role
   in the team and a flow are not cards: none is made or taken away from the log. Every agent that the log shows as a card's holder in
   between is added to the board's record of who has held it, also when it gave the card back: that record says who may not review the
   work. Agents that hold files claim them again as section 2 says, and a team that the log shows as newer than the board's is named in
   the verdict. A checkpoint stays bound to the claim it was made under, or goes. The board's counter goes above every number in the log.
4. **All or nothing for each board.** Every number between must be there, at most 10,000 of them, and every one that names a card of the
   project must fit. Otherwise the verdict is "cannot tell", also for a board that does not say its `hub_seq`: the cards stay as they were
   copied, and the enabled flows of the project stop for their owner.
5. **Nothing is invented.** The log does not hold a new card's detail, its dependencies or which card it reviews; for a card that was
   edited it says that, but not a new detail or new dependencies; and of a report it has at most 2,048 bytes of plain text, without its
   refs and without a word on whether it was cut. Such a card is marked as incomplete. A new one comes back in the Backlog and not in To
   do, its detail saying that the text was lost, and no agent may review on its account. A report's text from the history is marked as
   possibly incomplete, whatever its length.
6. **An Accept is taken over, not made again.** It keeps its person, report and time. No event is written for it, no notice goes out a
   second time, and no new decision or signature is claimed. The same holds for a Return and for every other fact that is taken over as
   the log has it. A value that the hub itself chose otherwise than the log, as the Backlog for a new card, is stated as an ordinary
   event of the hub, or the window, which is built from the log, would go on showing the other one. These events come after the border.
7. **Flows stay stopped for their owner,** as t-15684 does now, because what a flow has done is not in the log. The owner starts it
   again, now on cards that are true.
8. **The verdict is kept.** It is stored beside the board, with the range it was made for, its reason and the incomplete cards, and not
   derived again: the board's next ordinary change gives it a new `hub_seq`, after which nothing would show that something was missed. The
   owner sees it until they put it away, across restarts and in a project without a leader. The audit gets one row for each board. The
   notice to the leader is an extra, not the way it is told.
9. **Written in one transaction.** The caught-up cards, the board's new `hub_seq`, the verdict, the audit row and the events of point 6 are
   stored together, for one board at a time. A start broken off in the middle leaves each board either as it was copied or finished, and
   the next start does only the ones without a verdict for this takeover. The board's new `hub_seq` is the number of its last event from
   point 6, and the border where it has none, or the next takeover would catch the same board up again and stop its flows for nothing.
10. **Numbers nobody can know.** What happened after the stream's last event is in neither half, and how much that was cannot be known.
    With its verdict each board's counter skips 100 numbers, once for each takeover. This makes it unlikely that a number an agent still
    holds from that moment is given out again; it does not rule it out.

**The old hub coming back** keeps the rule of section 4: what it wrote after the takeover is not applied, and the owner sees it as a list.

**What stays as it is,** also after a yes:

- Where the verdict is "cannot tell", people and agents are where they are today. The window still shows the claim or the report from the
  log, the board does not know it, a second agent can claim the card, and an Accept of that report is refused. What is new is that the
  owner is told.
- Every enabled flow of a project whose board was behind stops, whatever the missed change was, a new title too. The owner starts each
  one again by hand. The hub cannot tell a harmless change from one the flow depends on.
- The window has no place for the verdict yet. Until it has one, a person who opens neither the audit nor `agora doctor` does not learn
  that cards are incomplete. The place should be settled before the build begins.

**Cost.** An ordinary start does nothing of this. After a takeover the hub reads its own events of about 5 s, by the index on producer and
number, whatever the size of the boards. A board that is behind is then stored whole once, as any change of it is.

**Not chosen: sending changed rows at once.** The [settings delta](../reviews/2026-12-06-replica-settings-delta-schema-supplement.md)
would bring a board within the stream's lag and would keep a card's detail too. It needs a schema change, only makes the gap smaller, and
the rules above would be needed all the same. It can follow.

**To settle when it is built:** where the owner sees and puts away the verdict. A new message for it would be a schema change with its own
decision; the audit and `agora doctor` can say it without one.

### Tests before it ships

- A claim, a report, an Accept, a Return, a give-back, an archive, an edit and a new card, each in the log and missing on the copied board:
  the board knows it, and a second agent's claim is refused.
- A claim and a give-back by the same agent, both in the log only: that agent is refused as the reviewer of the card.
- A new card that the log shows in To do: the board and the window both show it in the Backlog, also after another start, and the event
  that says so is written once.
- One event missing in between: the cards do not change. The verdict is still there after an ordinary change and a restart, also in a
  project without a leader.
- 10,000 events to catch up and the takeover's record after them; the hub ended after the first of two boards; a second start: the same
  border, the finished board not touched, the numbers skipped once.
- A board with no row in the copy, and a board without its `hub_seq`.
- An ordinary restart: no event read, nothing written.
- The takeover drill, with the hub ended between an event and its table round.
