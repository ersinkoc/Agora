# Automatic hub takeover with three or more machines: plan (ADR-0086 step 5, M3.9, t-3558)

Date: 2026-12-06. Author: blackview/agent-188, for agent-191 and the maintainer. Sources: [ADR-0086](../adr/0086-any-machine-can-be-the-hub-one-authoritative-hub-with-takeover.md)
sections 4, 8 and 9 and Amendments B to D, [hub-takeover.md](../design/hub-takeover.md), [hub-replication.md](../design/hub-replication.md), threat
model T102, T103, T108 and T109, `crates/agora/tests/hub_takeover_partition.rs`, `hub_takeover_standby.rs` and `takeover_drill.rs`.

**Outcome: this step needs schema and maintainer decisions, so nothing of it is built yet.** The questions are in section 5, with a
recommendation for each. Section 6 has one test-only step that needs neither, offered in case it is wanted meanwhile.

**Decided (2026-12-06).** The maintainer accepted every recommendation ("hepsine evet"). The decision is
[ADR-0086 Amendment E](../adr/0086-any-machine-can-be-the-hub-one-authoritative-hub-with-takeover.md), and its exact schema text is
[the schema supplement](2026-12-06-auto-takeover-schema-supplement.md).

## 1. Where things stand

- Built: step 1 export and import, step 2 the signed hub record, step 3 manual takeover with partition tests P1 to P6, and step 4
  continuous replication with its drill (t-947 4a to 4f, Amendments B to D). Roadmap M3.9 still shows step 4's box unchecked;
  the ADR's "Built" section and `takeover_drill.rs` say it is done.
- **Not yet in real use.** On the maintainer's hub (blackview, 0.3.57), `agora hub standby list` answered on 2026-12-06: "No machine
  has been allowed to keep a standby copy." No manual takeover has run on the real machines; only the tests and drills have run
  one.
- **The ADR's own gate.** Section 4 says automatic takeover is "not recommended before the manual path has run in real use", and open
  question 1 answers "automatic (step 5) only after the manual path has run for a release and only with three machines".
- **Windows.** Step 5 ships on Windows only after ADR-0077 code signing (section 8). `release.yml` has the SignPath step, but it signs
  only once the maintainer's four SignPath settings exist, and whether they exist is not visible from here.

## 2. What the ADR allows (section 4, three or more hub-capable machines)

- **The hub lease.** The serving hub keeps serving only while it has heard, within **60 s** on its monotonic clock, from a majority of
  the hub-capable machines, itself included. After a suspend it checks again before it serves.
- **Who may start a takeover, and when.** A standby may propose one only when all of these hold:
  - the hub has been silent for **90 s**;
  - a majority of the others agree that the hub is unreachable;
  - the owner has given a **pre-signed grant** for this promotion ("machine S may take over from hub H at epoch n+1 when a majority
    agrees"). The grant expires (about 30 days) and can be revoked.
- **Why both cannot serve.** The lease (60 s) is shorter than the wait (90 s), so a minority hub has stepped down before a new one
  starts. A VM paused past that margin is the known hole; fencing by epoch is the second line.
- **Candidate order.** The owner's list in the record; a tie is broken by the longest replicated position, then the machine id.
- **Defaults and limits.** Off by default. Never with two machines: there the owner is the quorum. On Windows, only after ADR-0077.

## 3. What exists that step 5 can build on

- **`HubRecord`** (`devices.proto`) carries: group, epoch, serial, the hub's name and addresses, its CA's fingerprint and PEM, the
  previous record's hash, `issued_at_ms` (display only), the signer and the signature. It has **no member list, no candidate order
  and no expiry**. A node follows the highest `(epoch, serial)`. Two records of one pair are both refused (P4). Only one of the owner's
  own devices, not revoked, signs (T102).
- **`StandbyGrant`** carries group, node id, `allowed`, serial, time, signer and signature. It is per machine and ordered by serial. It
  is in force while its signer is still an owner device and the machine holds an unbroken certificate. The hub checks it on every
  serve. It has **no "may take over by itself" flag, no expiry and no order**.
- **The takeover** (`agora hub takeover --from-standby`, `standbyrun.rs`) refuses a copy that is fenced, withdrawn, of another group or
  epoch, or that a newer record held on this machine supersedes. It then:
  - makes the new CA on this machine (option E);
  - signs the epoch n+1 record with **this machine's terminal device key**, which must be an owner device (hub-takeover.md section 1);
  - probes the old hub and refuses `--yes` when it answers;
  - knows its lag exactly when the head came on the stream (Amendment D).
- **Fencing.** A hub steps down only on a machine's proof (`Hello.hub_record`), stays down, and keeps its suffix in
  `superseded-<E>.db` (T103).
- **Liveness, as built.**
  - Each standby keeps one replication connection to the hub: the stream, plus the feed every 4 s with silence and stall timeouts. The
    hub can therefore tell which standbys are attached.
  - A standby knows when it last heard the hub (`standby/head`, `acked`, and "last heard").
  - **Standbys listen on nothing and dial only the hub**, so they cannot hear each other.
  - Nodes dial only the hub.
  - UDP 7446 (`AGORA-FIND1`, HMAC-tagged under the group key, nonce-bound) is answered only by a serving hub.

## 4. What step 5 needs that does not exist

Each gap below needs new protocol messages (schema, the maintainer's OK), and G1 and G3 also need an ADR-0086 amendment.

- **G1: who signs epoch n+1 when nobody is there.** Option E means the new CA exists only from the takeover on, and the record must
  carry its fingerprint, so the owner cannot sign that record in advance as it stands. The options:
  - **(a) The standby's own owner key signs, under an owner-signed auto-takeover grant.** This is what the manual takeover does today,
    gated by a grant the standby holds: a new message, or new `StandbyGrant` fields such as "automatic until" and an order. Nodes see an
    ordinary record, so no node change is needed. Its limit: the conditions (90 s, majority) are enforced by the standby's own code. A
    machine with an owner terminal key can already take over manually, so this adds consent and conditions, not new power. A machine
    without an owner key cannot be a candidate.
  - **(b) A pre-signed record.** At grant time the standby makes its future CA, and the owner signs the complete epoch n+1 record. The
    record message is unchanged and the candidate needs no owner key. Its costs:
    - every record change (an address, a name) makes it stale until the owner signs it again;
    - two standbys holding n+1 records that both publish form a same-epoch conflict, and every node refuses both;
    - a future CA's key sits on each candidate, so "the CA key on one machine at a time" (option E) no longer holds.
  - **(c) Votes that nodes verify.** The record comes with the majority's signed votes, and nodes check them, so a compromised standby
    alone cannot take over. It is the largest change: the node's record rules, schema, and T102 and T103.
  - **Recommendation: (a)**, with the residual stated in T103: a standby holding an owner key enforces the conditions itself. (c)
    stays possible later as an addition.
- **G2: the member set and the order.** The lease and the vote must count a majority of **one fixed list**, or two majorities need not
  overlap. Today no list exists: grants are per machine, and the record has none. The options:
  - **(a)** a field on `HubRecord` listing the candidate machines in order. It is owner-signed, every machine has it, and a change is a
    new serial;
  - **(b)** the list derived from the grants in force.

  **Recommendation: (a).** The ADR already says "the owner's list in the record", and (b) lets a grant or a withdrawal change the
  majority under a running election.
- **G3: how standbys agree while the hub is dead.** They listen on nothing. The options:
  - **(i)** a TCP listener on each standby, which breaks section 1's "listens on nothing" and needs a Windows firewall rule and macOS
    Local Network permission;
  - **(ii)** a vote request and answer on the UDP 7446 path. The request is HMAC-tagged under the group key like FIND. The answer is
    signed with the voter's node certificate key, whose key hash the candidate's copy holds (`devices.csr_key_hash`). Neither the vote
    nor its check needs new keys;
  - **(iii)** through the hub, which is impossible when it is dead.

  A vote reads: "V has not heard hub H at epoch n for at least 90 s, and votes C for epoch n+1". A machine gives one vote per epoch and
  keeps it on disk, so two candidates cannot both reach a majority. **Recommendation: (ii)**, as an amendment to section 1: a standby
  answers vote requests on 7446 and nothing else. The Windows and macOS rules for UDP 7446 still have to be checked on WHITE and the
  mac.
- **G4: what a hub does when its lease lapses.** It stops serving windows and machines, like a hub that stepped down, but it can
  return: it serves again once a majority is back, unless a proof of a newer epoch came. This needs a new error code (proposed:
  `hub.lease_lapsed`) and locale lines. It is an availability change: two machines asleep make a three-machine hub go dark, so it applies
  only when automatic takeover is switched on.
- **G5: laptops.** A hub on a machine that sleeps every night would be taken over every night. **Recommendation:** only machines the
  owner lists as candidates (G2) are ever proposed, and the window warns when a listed machine is a laptop. The others still count
  toward the majority.

## 5. Questions for the maintainer (through agent-191)

1. **The gate.** Start step 5 now, although no standby has been granted on the real machines and no manual takeover has run there? The
   ADR's answer is "after the manual path has run for a release". **Recommendation:** first grant one standby on the real setup (for
   example mac or gmktec for blackview's hub) and run one manual takeover and back. Meanwhile build only test-only work (section 6, S0).
   Questions 2 to 6 can be decided now, so the schema is ready once the gate opens.
2. **G1, who signs:** (a) the standby's own owner key under an owner-signed auto-takeover grant; (b) a record pre-signed with a pre-made
   CA; (c) votes that nodes verify. **Recommendation: (a).**
3. **G2, the member set and order:** (a) a list in the hub record; (b) derived from the grants in force. **Recommendation: (a).**
4. **G3, the vote channel:** (ii) a signed vote over UDP 7446 with the group-key tag, amending section 1 so a standby answers votes only;
   (i) a TCP listener on standbys. **Recommendation: (ii).**
5. **Windows.** Until ADR-0077 signing is active, may a Windows machine vote and count toward the lease but never be a candidate?
   **Recommendation: yes.** Please also say whether the SignPath settings exist.
6. **G4, the lapsed lease:** with automatic takeover on, a hub that loses its majority stops serving windows and machines until the
   majority is back (`hub.lease_lapsed`). Agents and nodes go on, as with the hub off. **Recommendation: yes**, off by default per hub
   group, switched on by an owner-signed setting with the list of question 3.

## 6. Steps (each pushed in under 1 h; S2 onward only after the answers)

- **S0, test-only, needs nothing.** Two standbys for one hub in `hub_takeover_standby.rs`. After a manual takeover on standby 1:
  - standby 2's copy is fenced (`older_epoch` or `hub.superseded`), and its own `--from-standby --yes` refuses;
  - the old hub steps down on proof;
  - the fake agent answers throughout.

  This proves the safety property step 5 stands on, with today's code. No test runs two standbys now
  (`a_standby_copy_takes_over_only_when_it_should` has one).

  **Built** (`a_second_standby_follows_the_new_hub_and_cannot_take_over_from_it`). The second standby is not fenced by the new hub: once
  its machine follows the record and its node renewed there, it gets a snapshot of epoch 2 and stays the new hub's standby (the old
  hub's grant is in force there). From that copy a takeover is refused while the new hub answers. It found the renewal gap in
  follow-ups ("A machine that joined or renewed less than an hour before a takeover…").
- **S0b, the pure rules (no schema, no I/O).** **Built** in `crates/agora-core/src/auto_takeover.rs`, Amendment E's rules as plain
  functions with unit tests. The module covers:
  - when a takeover part is in force, the majority, and each candidate's wait (90 s plus 30 s per candidate before it);
  - the hub's lease over a 60 s window, with its lapse and regain changes and the recount after a suspend;
  - a member's answer with each refusal code, and the vote book (one vote per epoch, written before the vote leaves);
  - the candidate's tally, and the nonce window.

  One test goes through every vote assignment of lists of 2 to 6 members and checks that two candidates never both reach a majority.
  S4 to S6 use these rules.
- **The live check of answer 1.** The steps are in [the takeover drill runbook](2026-12-10-takeover-drill-runbook.md) (2026-12-10,
  which replaces [the live takeover checklist](2026-12-07-live-takeover-checklist.md) of the 2026-12-06 rehearsal; the maintainer
  agreed to run it after S6b, before S6c).
- **S1, observe only (after question 1).** The hub records when it would have held or lost the 60 s lease, and the standbys record how
  often 90 s of silence happened. `agora hub status` shows both. Nothing is enforced. It is local files and locale lines, no schema. It
  measures flapping on the real machines (Wi-Fi, sleep) before anything acts on it.

  **The hub's half is built** (2026-12-10, `crates/agora-hub/src/lease_watch.rs`). Until a record carries a takeover part in force,
  the machines counted are those holding a standby grant in force, the widest list the owner could sign. Every frame of a
  standby's replication connection is stamped (`Replication::heard_from`). Every 5 s the hub feeds `HubLease` with those stamps and
  counts again after a suspend (the wall clock running 10 s or more ahead of the monotonic one). It writes `<hub dir>/lease-observed`
  on each change and at least each minute: counters and the last lapse only, never a list. It refuses nothing and records no event
  or audit row.

  **The standby's half and the status lines are built too.** A standby stamps each frame its hub sends
  (`standby_client::follow_heard`). Every 5 s it counts each silence of 90 s or more once, from the last frame or from the run's
  start, and writes `<standby dir>/silence-observed`: the count, the longest silence, the last one's start and end, and whether one
  is going on. `agora status` shows, under a running hub and only with three machines or more, what automatic takeover would have
  done ("would have paused", never "paused"), and under a running standby, its silences.
- **S2, schema (one step, maintainer's OK).** The grant (G1 a), the record's candidate list (G2 a), the vote request and answer (G3 ii),
  `hub.lease_lapsed`, and the capability `hub.auto_takeover.v1`. Golden fixtures, `scripts/check-schema.sh`, and the web suite.
- **S3, the grant end to end.** The owner's card and `agora hub standby allow --auto`. The hub keeps it as an event. The candidate keeps
  it, and withdrawal and expiry are checked.

  Since Amendment E the grant is the record's takeover part, signed in the owner's window (supplement section 4), so there is no
  `--auto` flag. **The hub's half is built** (2026-12-10, S3a): `agora_hub::hub_record::takeover_in_force` reads a part as in force or
  off; a publish with a part is checked whole against this hub's machine, the standby grants in force, what each standby stated
  (`hub.auto_takeover.v1`, kept in memory since the hub started), Windows (only a voter) and an end at most 90 days ahead; one serial
  with another part is a conflict; the draft carries a part that has not ended. `agora hub record` shows the part. A command-line way to sign a part is a
  follow-up (built 2026-12-11, t-6136: `agora hub record --takeover`). **The window's half is built** (S3b): the owner's window signs a part with the record's own device key whenever the draft
  carries one (the record card says so, with the end); the machines page has an "Automatic take-over" card, only while the hub states
  `hub.auto_takeover.v1` (S4), to set up, change or turn off the list (machines allowed to take over, their order, Windows only voting,
  7 or 30 days), docs/ux/main-window.md "Automatic take-over".
- **S4, the lease.** The hub counts itself plus the attached candidates of the record's list, on its monotonic clock, re-checks after a
  suspend, and stops and resumes serving with `hub.lease_lapsed`. Reviewed (hot path: the serve loop).
  **Built** (S4, after the 0.3.65 tag): S1's watch counts the members of the record's part when that part is in force and names this
  hub's machine (`hub_record::lease_part`), every second, and acts through `lease_watch::LeaseGate`, atomics the serve paths read
  (a window's subscribe and open connection, a machine's `Hello` after the proof check and its open connection; never a standby's
  replication). It fails closed: a look older than 5 s counts as lapsed, measured on the monotonic clock, never the wall clock
  (agent-224's review); the first look comes before the listener, and a suspend makes it count again. The monotonic clock stops
  during a system suspend, so right after a resume the gate holds the state from before it until the watch's next tick (at most 1 s),
  which sees the wall clock ahead and counts again from zero: a resumed hub may serve for about a second before it pauses. Accepted
  (agent-224, 2026-12-10): other machines need 90 s of silence to act, so that second cannot meet a takeover, and the serve paths stay
  on atomics only. Audit rows and log lines on each
  change, `agora status` lines "on" and "paused". Inert until the capability is stated, since no part can be in force before a standby
  states `hub.auto_takeover.v1`; the hub and the standby state it together, with S6 (agent-224, 2026-12-10).
  Before S5: `agora hub record` turns a part off from the hub's own machine, also while the hub is paused. **Built** (S4b): agent-224
  chose a file in the hub folder over the local socket (2026-12-10), so the paused hub's serve paths stay closed:
  `agora hub record --takeover-off` writes the owner-signed record to `<hub dir>/record-offer`, the hub takes it within a second only
  when it removes the part and nothing else, from a file no other user can write (docs/specs/protocol.md).
- **S5, votes.** The standby answers vote requests on 7446 (the HMAC tag, the nonce window, rate limits shared with FIND, one vote per
  epoch kept on disk). Reviewed (networking). **S5a** builds the voter inert: `agora_hub::vote_answer`, run by `agora hub standby run`,
  with its sockets open only while its machine is listed in a part in force, which nothing can make before the capability is stated.
  It never votes for its own machine, and logs a refusal at most once a minute per source (agent-224, 2026-12-10). **The capability
  `hub.auto_takeover.v1` is stated with S6, not S5** (agent-224, 2026-12-10): stated without a candidate, a hub that lost its majority
  would pause and nobody would take over, so the window's option appears only once takeover works end to end.
- **S6, the candidate.** After 90 s of silence, in the record's order with the tie-break of section 2, it asks for votes. With a
  majority it runs the existing `take_over` with the votes as its proof, and audits `hub.takeover_auto[epoch=N]` with the voters.
  Design (agent-224, 2026-12-10): requests go to the LAN as `AGORA-FIND1` does (answer 1; members on another network are a
  follow-up); every refusal of the takeover is checked before any vote is asked (answer 2), since an epoch's votes are given once;
  the takeover runs as a detached `agora hub takeover --from-standby --yes --auto`, refused unless the standby's fresh, private and
  matching `auto-takeover` file is there, never skipping the old hub's probe (answer 3); the new record carries none of the part's
  four fields. S6a and S6b land inert; **S6c, stating the capability, waits for the maintainer's drill** (a manual takeover and back
  on the real machines). **S6a built:** `agora_hub::vote_ask` (the round: its own vote through the voter's book, one request per
  socket with a nonce of its own, the count) and `ask_for_votes` in `agora hub standby run`, with every refusal that can be known
  before the takeover runs checked first (`could_take_over` and `takeovercmd::auto_refusal`, which looks at the copy as the
  takeover does and probes the old hub); a won round is logged only. Open for S8's A5: a SIGSTOPped hub's kernel still accepts TCP,
  so the probe finds it answering and no takeover starts.
  **S6b built:** a won round writes `<standby>/auto-takeover` and starts `agora hub takeover --from-standby --yes --old-hub NAME --auto`
  detached in a scope of its own (`agora_platform::detached_outlives_service`; proven on blackview 2026-12-10 against a
  `KillMode=control-group` user unit, as gmktec's `agora-standby` is); the takeover checks the file and every refusal before it stops the
  standby (one attempt per outage), shares its refusals with the candidate (`takeovercmd::Refusal`, `owner_here`, `check_copy`,
  `check_kept`), listens on the old record's port with the reachable addresses first (`auto_listen`, `auto_order`; the Docker-on-172
  limit is in docs/specs/pairing.md), audits `hub.takeover_auto[epoch=N,voters=…]`, then starts the hub as the machine's other roles
  start and has its node follow (`serve_after_auto`, each failure audited). `crates/agora/tests/hub_takeover_standby.rs`
  `a_won_round_takes_over_starts_the_hub_and_follows_it` runs it on real processes.
- **S7, the window and status lines.** The machine card shows candidate, voter or neither, and the time of the last lease lapse.
- **S8, the drill.** `crates/agora/tests/takeover_auto_drill.rs`, real processes on three machines plus a node with `agora-fake-agent`;
  every case asserts the agent keeps answering and no revoked device comes back:
  - **A1, kill the hub.** Exactly one standby takes over within 90 + 60 s, and the node follows.
  - **A2, partition the hub alone.** It steps down by lease before 90 s, the majority side takes over, and on healing the old hub is
    fenced.
  - **A3, two candidates at once.** One wins, because one vote is given per epoch.
  - **A4, an expired or withdrawn grant, or a machine not on the list.** No takeover.
  - **A5, a paused hub process (SIGSTOP past 90 s).** On SIGCONT it checks its lease before serving and steps down on the new epoch's
    proof.
  - **A6, a standby paused under 90 s.** Nothing happens.
  - **A7, two machines only.** Automatic takeover cannot be switched on.

  Windows and macOS: the vote over UDP 7446 and the standby's firewall and Local Network behaviour, asked of WHITE and the mac.

## 7. Threat model, when built

- **T103 grows:** an automatic takeover is signed by a candidate's owner key under a grant. A compromised candidate holding an owner key
  could already take over by hand; the grant adds conditions, not power.
- **New row:** forged or replayed votes. A vote is HMAC-tagged and nonce-bound, signed by an enrolled machine's key, given once per
  epoch, and counted only from the record's list.
- **Stated:** a VM paused past the margin is caught by the epoch fencing, not the lease (ADR-0086's known hole).
