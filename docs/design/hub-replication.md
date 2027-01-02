# Hub replication: a standby that keeps up, and the takeover drill (ADR-0086 step 4, M3.9)

Proposed by agent-86 on 2026-12-03 (t-815) and reviewed by agent-113 the same day: decisions 2 and 3 agreed within ADR-0086;
decisions 1 and 4 change or answer the Accepted ADR's text, so they are **ADR-0086 Amendment B (Proposed)**, the maintainer's to
decide; the schema (decision 5) is fine in shape and waits for decision 1. Builds on step 3 (manual takeover, done:
`docs/design/hub-takeover.md`, a6d071aef..879125d95, ea90af470) and step 1 (export/import, fc346e308). Nothing here is built yet; the
measurements of section 10 come first, since they depend on no decision. Decisions are marked **decision** and collected in section 11.

## 0. Scope

Step 3 takes over from **the last `agora hub export`**: the RPO is the export's age. Step 4 makes a **standby** machine hold a copy that
is seconds behind, so a manual takeover loses at most the numbers of ADR-0086 section 2, and proves them with a **drill** that fails
above them. Still manual: the owner signs every takeover (step 5 is the automatic one, three machines or more, off by default).

In: the standby process and how the owner allows one; the event stream; the table feed; the semi-synchronous completion of
revocations, device removals and approval decisions; acknowledgements to machines that follow replication; detaching a standby that
stalls; the takeover from the standby's copy; the window's word on the standby; the drill and the measurements; the schema.

Out: automatic takeover and leases (step 5); "apply again" for work that diverged on a partitioned old hub (left out of step 3 too:
section 8 proposes it stays out); replicating anything secret (never: no `ca.key`, no `token`, no server key; ADR-0086 section 2).

## 1. What the hub holds, and what reaches the standby

From `crates/agora-hub/src/store.rs` today (schema version 25): the append-only `events` log (`pos`, `producer`, `seq`), and the
tables of `EXPORTED_TABLES` (`producers`, `settings`, `devices`, `users`, `grants`, `user_devices`, `device_endorsements`,
`device_revocations`, `passkeys`, `sessions`, `audit`, `resyncs`, `metrics_tokens`, the plugin and theme catalogs, `user_settings`,
`user_settings_tags`, `shared_items`, `shared_item_refusals`, `task_review_projects`). The standby receives **exactly the export's
set**, by the same allow-list: step 1's test that classifies every table `sqlite_master` lists also covers the feed (a table not
listed never leaves; `enrollment_codes` and `signin_codes` die with a takeover, as in step 3). Three facts shape the design:

- **The events log is never trimmed today** (no retention in `store.rs`); a standby copies all of it once, then the tail.
- **Other processes write to `hub.db`** (the front door, `agora hub enroll`, the terminal client's sign-in codes; `store.rs`
  `write_tx`): the hub process does not see every change, so the feed cannot rely on in-process hooks alone.
- **`audit` is append-only by trigger and, from schema 26, a hash chain** (ADR-0086 open question 7, Amendment B decision 4, built
  first as its own change): the table `audit_chain`, exported with `audit`; its format is in `crates/agora-hub/src/audit_chain.rs` and
  T108. The drill of step 4 checks with `agora hub audit verify` that the chain links across the takeover (the takeover's row follows the
  last link of the hub before).

**No bearer value is copied** (checked for agent-113 against `store.rs` and the code that writes each table; the export of step 1 and
the takeover of step 3 carry the same set today). `sessions` holds `token_hash`, the SHA-256 of a 128-bit random token
(`signin.rs` `new_token`, `token_hash`); `metrics_tokens` holds the SHA-256 of a 256-bit random `agm_` token (T24); `passkeys`,
`user_devices` and `devices` hold public keys, serials and key hashes; `device_endorsements` and `device_revocations` are signed public
facts; `audit` names a session only by its short handle (a hash of the hash). Nothing in the copy lets its holder sign in or scrape:
replaying needs the raw token, which only the browser or the scraper holds. One value is a **guessing target**: `settings`
`screen_password` is a salted PBKDF2-SHA256 hash (600,000 rounds, `password.rs`), so a stolen `standby.db`, like a stolen export or
backup, lets an attacker guess the screen password offline at that cost. It stays in the copy (a takeover must keep the screen password,
ADR-0067) and T103 says so. `hub.group_id` is copied too; the standby's own node already holds it in its record.

## 2. The standby

**Who may be one.** A machine whose node is enrolled in the group and that the owner allowed: "Let this machine take over" on the
machine's card in the owner's full window, or `agora hub standby allow MACHINE` on a machine with an owner terminal key. It is an
owner-signed **standby grant** (the same signing as the hub record: an owner's own device, `trusted-devices.owners` on machines,
`Hub::owner_device_key` on the hub), kept by the hub in `settings` and as a hub event, audited, and withdrawn the same way.

**Decision 1 (certificate).** ADR-0086 section 1 says a certificate of a new usage, `hub-standby`. Proposed instead: the standby uses
**its node's own certificate** (the machine is already enrolled, ADR-0085 renews it, a revocation of the machine ends it), and the hub
serves replication only to a node id that holds a standby grant. A new usage would add a second enrolment, renewal and revocation path
for the same machine with nothing gained: the grant is what authorises, and it is signed by the owner, not by the hub. The ADR's intent
(a security grant the owner gives explicitly, never silent) is kept.

**The process.** `agora hub standby run` (a second unit beside the node, installed by `agora hub standby enable` once the machine holds
a grant; `agora service install` offers it on such a machine; the per-OS unit is `servicecmd.rs`'s, as for the hub and the node). It:
- listens on **nothing** (no client port, no node port; the panel's loopback endpoint of ADR-0086 section 1 is not needed in step 4:
  the takeover is `agora hub takeover --from-standby` on the machine);
- dials the hub the node dials (the node's `link` URL and the record's addresses, the node's pinned CA, the node's certificate) and
  speaks only the replication streams of section 5;
- keeps `<standby dir>/standby.db`, written through `write_private` (owner-only on Unix, private ACL on Windows), never opened by a
  serving hub until a takeover imports it;
- keeps nothing secret of the hub, and shows in `agora status` as "standby: N s behind" or "standby: not connected (since …)".

A stop request interrupts a pending connection as well as an active replication stream. If the old hub accepts
a connection but never replies, stopping the standby for shutdown or takeover need not wait for the connection
attempt to time out (t-11919).

**When the owner withdraws the grant** (the same card, or `agora hub standby withdraw MACHINE`; an owner-signed
`StandbyGrantWithdrawn`), the hub ends the standby's connection with it and refuses the next one (`hub.standby_not_allowed`). A standby
given the **signed withdrawal** (on its connection, or in the record of grants it fetches when refused) checks the signature against
its node's owner devices, then stops replicating, **deletes `standby.db`** (and its journal files) and keeps only a small marker
(`withdrawn` with the time and the signer); `agora status` then says "standby: withdrawn by the owner on <date>; its copy was deleted",
and the unit stays idle until a new grant (or `agora hub standby disable` removes it). Deleting is the point of withdrawing: the copy
holds the people, their devices and the guessing target above, and a machine the owner no longer trusts to take over has no use for it.
A refusal **without** a signed withdrawal (a hub restored from an export older than the grant, or a hub that lies) only stops
replication: the copy is kept and marked "not allowed by the hub since <time>", so an unsigned word can never make every standby throw
its copy away while the hub is in doubt.

On Windows the standby only dials out, so it needs no firewall rule; the rule of ADR-0086 section 8 is created at the takeover step, as
in step 3 (a machine without it is not offered as a takeover target).

## 3. The event stream

The standby asks for "every event after `pos` N", the resume the windows and the machines already use (`EventStore::events_after`, pages
by position), and the hub then sends each event as it is stored. The standby appends each **with the hub's `pos`, `producer` and `seq`
unchanged** (a new `append_replica` in `store.rs`: refuses a `pos` that is not the next one, so a gap is a resync, never a hole) and
acknowledges `pos` after its commit. Batches: as many events as fit one frame (`DEFAULT_MAX_PAYLOAD`), acknowledged per batch.

**First copy.** A standby that holds nothing, or whose `pos` is ahead of the hub's (another group, or a hub restored to an older
export), starts from a **snapshot**: the hub makes an export (`export_to`, the step 1 path, so the same allow-list) into its own
folder, streams it in chunks, and deletes it; the standby verifies it (`verify`, the group id against its grant) and replaces
`standby.db` atomically (write beside, `fsync`, rename). The stream then resumes after the snapshot's last `pos`. The same path repairs
a standby whose `pos` the hub does not know.

## 4. The table feed

The other tables are small and mutable, so they are not log-shipped (ADR-0086 section 2, option A). Every **30 s** (section 10's measurements propose **5 s**), and **at once**
after a security-relevant change made in the hub process (a revocation, an endorsement, an enrolment, a user, role or grant change, a
device registration or removal), the hub computes a **digest per table** (SHA-256 over its rows in primary-key order) and sends the
tables whose digest changed since the standby's last acknowledged one, each as its rows, chunked. Changes made by other processes are
caught by the 30 s round. `audit` is append-only, so it goes by its tail (rows after the standby's last `id`), not whole. One change
a row has after it is written (its outcome leaving `sent`) is not in that tail; from schema 26 the audit chain says it: `audit_chain` is
append-only with no change at all, so it goes by its tail (links after the standby's last `seq`), and each new link names what to send:
a row link its `audit` row, an outcome link that row's new outcome and signer. The standby applies them in link order, so its copy of
the chain verifies as the hub's does (t-947 slice 3 measured digesting either table whole at 0.1–0.3 s now and 1.4–2.6 s at ten times
the history, section 10).

The standby applies one feed message in **one transaction** (delete the table's rows, insert the received ones), so a table is never
seen half replaced, and acknowledges the feed's sequence number after commit.

**`producers` is capped to the copy's own events (F2400, agent-182's replication audit).** The hub reads a table after the stream's
last look, so a round can carry a producer's number past the events the copy holds yet (events n1 1..4 applied, then the round with
`producers` n1=5, then event 5). Taken as sent, a takeover at that moment would answer the machine's resend of seq 5 as a duplicate
(`append_inner` decides by the number) and the event would be acknowledged and never stored, against section 8. So after the round's
digest is checked on exactly the rows sent, the copy keeps each producer sent at `max(held, min(sent, the highest seq of its events in
the copy))`; the rest arrives with the stream, and `append_replica` raises the number as each event is stored. A producer the copy held
but the hub no longer sends keeps its number only with events behind it in the copy.

The cap relies on one **invariant**: the hub never raises a producer's number without storing that event in the same transaction.
Checked when the cap was made (2026-12-04): `append_inner`, `append_batch_with_setting` and `append_replica` insert each event and raise
the number together; a duplicate or a gap stores and raises nothing; a resync's jump (ADR-0054) stores the event at its number; an
event the hub refuses is never numbered, so the cap cannot let one in again; nothing deletes from `events`. A snapshot is one consistent
read, and an import raises numbers to their events (`repair_producers`) and never lowers them. A retention that prunes old events one
day keeps the cap correct as long as it never lowers a number: the number the copy held (from the snapshot, or raised by events) is
never lowered by the cap, so a quiet producer whose events were pruned keeps its number.

**The audit chain is checked link by link (F2401 (i), agent-182's replication audit).** A hub restored from an older export keeps its
group and epoch, so it continues a standby's copy whose log is not a prefix of its own (section 3 checks only that the copy's position
is not ahead). The copy now checks every link a feed adds, in the transaction that adds it: each must be numbered one after the last
link the copy holds (a gap is a mismatch, never a skip) and hash over that link's hash and what it names, as `agora hub audit verify`
does (`audit_chain::first_not_following`). The seed is the last link the copy holds: a snapshot is one consistent copy of the hub's
file, so it brings the chain up to its last link, and an empty chain starts from zeros. A row link hashes the outcome and signer it
stores, so a legitimate later outcome (the row's own outcome link) never reads as a mismatch. A mismatch is a divergence (`chain`):
the part is not kept, and after repeats the copy is set aside and made again from a snapshot of the hub it is connected to, which is
intended, since the copy follows whoever is hub. **Not caught by this:** a restored hub that wrote no audit link past the copy's chain,
only events (agent-182's f2401: events of another machine at positions the copy already holds from the hub before). Telling that apart
needs the hub to prove its log is the one the copy continues, a last-event hash in `ReplicaHello` (a Proposed ADR-0086 amendment).

**Decision 2 (feed format).** Rows as the schema's own message (`ReplicaTable { name, columns, rows }` with typed cells) rather than a
SQLite file per round: no file is written on the hub for it, and the standby's schema version is checked per message. A standby on an
older schema refuses the feed (`hub.standby_schema`) and says so in `agora status`; an update of the standby machine fixes it.
**An update moves the standby too (t-15525).** The update restarts the machine's node; the standby is a process of its own. The node of
the new release, 90 s after its start, looks at the standby of its home every 20 s until it runs the same release (`run/standby.version`,
written before the copy is opened). A standby of another release is ended once, by force, with a note in `run/standby.update`, and its
supervisor starts it from the program on disk: at once, or after 30 s when that supervisor is from before this rule. It is ended only
while its hub is there: it has followed for 30 s, or was refused with `hub.standby_schema` within the last minute. So it is never ended
while its machine may ask for votes or takes over, and never on a machine that runs the hub. The copy stays and goes on. A standby that
does not begin within 60 s is started from the program before (`.previous`, beside the program), until its supervisor starts anew; the
program on disk, which the node runs, is not replaced. A supervisor from before this rule does not know that way back. Once it has begun
it is never sent back: opening the copy moves it to the release's store version, and that takes as long as the copy is big. A copy that a
new release has already moved to its own store version cannot be read by the program before; it is kept, and the next update or start of
the standby reads it.

## 5. Schema (additive; needs agent-113's OK under the maintainer's standing approval)

New messages in `schema/agora/v1/`, new capability `hub.standby`, new streams on the replication connection only (never on a node's
link):
- `StandbyGrant { group_id, node_id, issued_at_ms, signer_device_id, signature }` and `StandbyGrantWithdrawn { … }` (signed bytes
  `agora-standby-grant-v1`, golden fixtures, signed like the hub record);
- `ReplicaHello { group_id, epoch, after_pos, feed_seq, schema_version }` from the standby, answered by `ReplicaWelcome { epoch,
  last_pos, snapshot: bool }` or an error (`hub.standby_not_allowed`, `hub.standby_schema`, `hub.superseded`);
- `ReplicaEvents { events: [StoredEvent] }`, `ReplicaSnapshotChunk { offset, bytes, last }`, `ReplicaTable { feed_seq, name,
  digest, rows, last }`, `ReplicaAck { pos, feed_seq }`.

Error codes with locale lines: `hub.standby_not_allowed`, `hub.standby_schema`, `hub.standby_behind` (defined, not raised since
t-947 4e: the refusal of a copy behind by positions is a CLI line, section 7).

## 6. What waits for the standby

**What a standby holds** (built, t-947 4d-1). The hub keeps, for each attached standby, the position and the last flush it
acknowledged. A standby is attached from the first time it acknowledged everything sent to it outside a round in progress, so a standby
taking a snapshot or catching up holds nothing back. It stays attached until its conversation ends or it is detached. A flush asks every
conversation for a round at once (the events stored until then, then the tables that changed), and is held once a standby acknowledged
that whole round, which it counts as applied only once it committed the round's last frame (`round_last`). Without a standby attached
nothing waits, and the caller goes on as a hub without a standby does.

**Semi-synchronous completion** (ADR-0086 section 2; built, t-947 4d-3: `server::replica::after_standby`, `server/commands.rs`). While
at least one standby is attached, the hub answers a revocation (device, machine, endorsement), the standby grant and an approval
decision as done only after a standby acknowledged what carries it.
- **Order.** The change is committed and takes effect at once, applied and carried to the machines as before. Only its confirmation
  waits. The hub then asks every standby conversation for a round now (the feed runs at once after a security change: the events stored
  until then, then the tables that changed), takes the store's last position after that, and waits for a standby holding both.
- **Bound.** At most **2 s**; then it answers anyway and writes `standby.not_replicated[action=…]` to the audit, at most once an hour
  per action, so a dead standby does not fill the audit before its 60 s detach.
- **Where.** The wait is on a task of its own (the answer is kept with the commands on their way), never the client's loop, the hub's
  lock, the store's lock or the node loop. A client that leaves while it waits leaves nothing behind but that task, which ends at the
  deadline. Without a standby, or for a refusal, the answer goes at once as before.
- **Approval decisions.** The audit row of the decision is written when the machine answers, before the flush; the person's window then
  gets the answer once a standby holds it.
- **Covered, and deliberately not.** Covered: `DeviceRevoke`, `DeviceEndorse`, `NodeForget` (with refusing its return), the standby
  grant (`StandbyGrantSet`), a plugin's grant taken back (`PluginGrantRemove`: lost, the plugin would hold it again) and approval
  decisions. Not covered, because losing them in a takeover is safe or not about security: `PairApprove` (it widens trust; lost, the
  machine pairs again), `AgentForget` and other bookkeeping.
- **A standby that leaves during the wait.** The wait ends and the answer goes at once without a `standby.not_replicated` row; the
  detach is audited itself (`standby.detached`).
- **A full list of commands on their way** (256 per window): the answer goes at once, as without a standby.
- **The CLI writers** (ADR-0086 Amendment C, built in t-2320). `agora hub user add|role|remove`, project grants (`agora hub user
  grant|revoke`) and `agora hub devices forget` write `hub.db` directly, then ask the running hub to flush and wait (`StandbyFlush`, the
  same round and 2 s wait) and say whether a standby holds the change; with no hub running it reaches a standby once the hub runs and
  feeds it. Left: the moment between the command's commit and its request reaching the hub. `hub machines forget` goes through the hub
  and is covered.

**Acknowledgements to machines follow replication** (built, t-947 4d-2: `server/node.rs`; each connection keeps one entry per stored
batch, at most 64, the newest merged past that; an idle link looks again every 50 ms; a resend already held waits for where it is held;
the drill measured a machine's buffer at median 1, p99 11, at most 16 events at 56 positions/s). While a standby is attached, the hub acknowledges a machine's events only up to
the highest `seq` whose stored `pos` the standby acknowledged (per connection, a small queue of `(seq, pos)` since the last ack,
`server/node.rs`). So an event a machine produced is always on the standby or still in that machine's buffer: **node-produced events
lose nothing** in a takeover. The cost is a machine's buffer holding up to the replication lag; the drill measures it.

**Detach on stall.** A standby that has not acknowledged for **60 s** is detached: acknowledgements and completions stop waiting for it
at once, the audit says so, and the owner's window says "the standby is behind" (UI words: "standby machine", never "hub" or "node").
It reattaches by itself when it catches up.

**How the standby machine follows** (hub side built, t-947 4d-4; the window's words come with its web side). The hub records each standby
machine's state as its own event, `StandbyFollowingChanged`, on a change only:
- **States.** *Up to date* from its attach (it acknowledged what was sent), *behind* once data waited 10 s unacknowledged, *detached* at
  its 60 s stall, *not connected* when its conversation ends otherwise. A machine that never attached gets no record.
- **Bounds.** At most one record per machine and state in 10 s, and one a second for the whole hub: a flapping standby makes about two
  events per 10 s at worst. A conversation's end is recorded past the bound, once, so the log never keeps a stale "up to date".
- **Restart.** When a hub starts serving, every machine its log last recorded up to date or behind is recorded not connected, once,
  before anyone is served; a hub that stepped down writes nothing. A window's snapshot also shows not connected for a machine the hub
  serves no conversation now.
- **Visibility.** The owner's full window only, as the standby grant: the event, and `NodeSnapshot.standby_following` and
  `standby_following_since_ms`. A member's, viewer's or scoped window gets neither. Only the hub produces the event; a machine's is
  refused.

## 7. The takeover from the standby

`agora hub takeover --from-standby [--listen ADDR] [--name N]… [--yes --old-hub NAME [--max-behind-positions N]]` on the
standby machine: step 3's takeover from an export of `standby.db` (the same tables, so the same checks, import, CA rotation, signed
record, step-down by proof and partition behaviour). **Built** (t-947 slice 4e, `crates/agora/src/standbyrun.rs` `take_over`).

1. **Refused before any change** when the copy is **fenced** (`standby/fenced`, sticky: written whenever the standby is told
   `hub.superseded`, `older_epoch` or `other_group`, and cleared only by a welcome at the copy's own group and epoch, so a later
   `down` does not hide it), when `state` is there but is not a state (malformed, too long, a link), and
   unless the standby last said it follows, dials, has no link, or was refused for a reason that says
   nothing of the copy's group or epoch (`hub.standby_not_allowed`, `rate.limited`). This is an allow-list: every other word refuses,
   one this build does not know included. Named refusals: the hub said this machine was removed (`revoked`); the owner withdrew the
   permission, or there is no `standby.db`; the copy diverged, or could not be read or written; another schema (`hub.standby_schema`);
   another group (`other_group`); the hub follows a newer epoch than the copy (`older_epoch`), or it stepped down for one
   (`hub.superseded`): someone took over already. Each is a locale line ending in "Nothing was changed".
2. The standby role is stopped (and must stay stopped: a holder of its lock refuses the takeover). Its files are read again and step 1
   runs again, since a revocation, a withdrawal or a newer epoch can land during the stop.
3. **The hub folder** may be an empty mount when the standby is enabled. A machine configured to run its own hub
   cannot enable the standby. An occupied or inaccessible destination is reported before lag or a missing saved
   address. The same checks still gate the takeover. The destination is taken only when it does not exist or is empty.
   `--replace` is refused with `--from-standby` (a standby machine
   has no hub of its own, and a late failure could otherwise remove the only backup of what was there); a folder in use takes
   `--from EXPORT --replace` instead. A hub's backup before an import (`hub.db.before-import-*`) is never removed.
   The lock file and reserved scratch directories alone do not count as data. Earlier attempts are never deleted.
4. The copy is exported through a read-only connection with the export's own allow-list into a new private folder
   (`hub.db.from-standby`), inside an existing destination or beside a missing one. Step 3 checks the export from end
   to end before opening it. See [publishing the replacement](hub-takeover.md) for the install order and interruption cases.
5. **A newer record kept here** refuses too: a hub record kept by this machine's node with a newer epoch than the copy's means someone
   took over already. It fails closed. A kept record that is there but cannot be read (damaged, a link, too large), or a node folder
   that cannot be looked in, refuses as well. The node's folder is found as the node finds it: `--data`, else `<Agora folder>/data`. A
   node run with another `--data` needs the same `--data` here.
6. **How far behind.** `standby/head` holds the hub's head position as the last `ReplicaWelcome` announced it and when (this
   machine's clock). `standby/acked` holds the last committed position and when. `standby/session` names the run that keeps the copy
   (its process and start time) and when it started; only a run under the role's lock (started by its supervisor) writes it.
   - Behind means the positions the copy lacked at its last contact of the head its last welcome named: a lower bound only (F2403,
     agent-182's replication audit). The standby learns the hub's head only at a welcome, so a copy that is following live passes
     that head within seconds and what the hub stored after it is never known here; the copy is never shown as caught up (at least 0,
     the rest not known), and the offer says how old the head is.
   - It is known only when that run was running when the takeover began and started no later than the head was learned (agent-113's
     ruling): that run heard every write after it, or kept dialling for it.
   - It is not known without a head, when no run was running, when one started after the head (writes made while none ran are not in
     the copy and cannot be counted), or when nothing was committed since the head was learned.
   - With `--yes`, a lag not known at all refuses; a lower bound beyond `--max-behind-positions` (0 by default) refuses; otherwise
     the true lag is still not proven, so the takeover goes ahead only with `--accept-unknown-lag`, and its audit records it
     (`hub.takeover_lag_unknown[since=<when the head was learned>]`, outcome `accepted`, beside `hub.takeover[epoch=N]`). Until the
     hub's head comes on the stream (the proposed ADR-0086 amendment), `--max-behind-positions` is a refusal bound only; with that
     amendment `--accept-unknown-lag` goes away or does nothing.
   - The seconds are shown, never refused for: a takeover an hour after the hub died is normal.
7. The offer names the position the copy committed, how far behind it was, and when the hub was last heard ("writes after that are
   not in this copy").
8. **The old hub is probed** at each address of its record and the link's `host:port` (its path dropped). An IP address is used as it
   is; a name is resolved on a thread, waited for at most a second. Each connection gets a second. If it answers, or a name does not
   resolve in time or the resolver fails in any way (std cannot tell "no such name" from "resolver unreachable": it cannot be told),
   `--yes` refuses; in a terminal the offer warns.
9. **Declined or failed:** what this run made in the hub folder goes, and the standby role starts again when it was running: the
   machine is as it was. Since the standby then runs anew, a later `--yes` takeover knows the lag only after it hears the hub again.
10. **Done:** the standby role ends (removed from the login start and from `machine.toml`), the copy is kept in `standby/`, and the hub
    starts as in step 3. If the role cannot be removed everywhere, the takeover says so with what is left to do
    (`agora hub standby disable`) and exits non-zero, since a standby left listed would start again against the old hub.

**Known limit.** A standby that kept running but stayed cut off from the hub for hours while the hub lived on (a partition) shows 0
and 0 behind from its last contact; only "last heard" shows how long ago that was. The probe of the old hub covers this case in part.

The old hub, when it comes back, steps down on a machine's proof exactly as in step 3; its standby connection (if it was itself a
standby of someone) is refused with `hub.superseded`.

## 8. What is lost, and divergent work

Node-produced events: none (section 6). Revocations, device removals, approval decisions: none while a standby was attached. Other
hub-produced events (board edits from windows, task changes, chat the hub stored, audit rows, `NodeLink` history): at most the stream
lag (target 5 s) and the tables at most the feed's period (30 s). Leases and tasks that existed only in the lost window are rebuilt from
ADR-0055 resync where an agent still holds them, and shown as lost otherwise (as in step 3).

**Decision 3.** "Apply again" for work a partitioned old hub accepted after the fork (step 3 left it out): proposed to stay out of step 4
too. The old hub keeps that suffix in `superseded-<epoch>.db` (step 3); a later step can offer it to the owner as a list. Step 4's
numbers do not depend on it.

## 9. The drill (`crates/agora/tests/takeover_drill.rs`, real processes, like `restore_drill.rs`)

Hub A, standby B, machines N1 and N2 running `agora-fake-agent` agents that keep producing events, a window client that keeps editing the
board (a task changed every 100 ms), and an owner device that revokes a device while load runs. Then `kill -9` A at a moment chosen by
the test (after a revocation's completion, before the next feed round), and `agora hub takeover --from-standby --yes` on B. It measures
and fails above:
- **node-produced events lost: 0** (every `seq` each machine produced is on B's board, or still in that machine's buffer and arrives);
- **revocations lost: 0** (the revoked device is refused by B);
- **hub-produced events lost ≤ 5 s** (A's `hub.db` is read after the kill, WAL included, and compared with B's by `pos` and time);
- **table changes lost ≤ 30 s** (5 s if section 10's proposal is taken) (the last board edit and the last user change on A against B);
- **RTO ≤ 60 s** from the takeover command to a window on B seeing every machine, with **no agent stopped** (the key assertion of
  step 3, again);
- the old hub, restarted, steps down on N1's proof and serves nobody.

Plus a stall case (B paused with SIGSTOP for 70 s: detached at 60 s, machines' acknowledgements and completions stop waiting, B catches
up after SIGCONT) and a cold start (B with an empty folder takes the snapshot, then the stream).

**Built, part A (t-947 4f, on asynchronous replication, before 4d).** Every test is `#[ignore]`d (each runs for a minute or more) and
Unix only (a fake `systemctl` keeps the real login service out of reach). They run by name, one at a time, under a scratch `TMPDIR`:
`TMPDIR=$HOME/.cache/agt-tests-drill cargo test --release -p agora --test takeover_drill -- --ignored --test-threads=1 --nocapture`.
- `stream_and_feed_lag`: 45 s of load against a following standby.
- `stall_and_detach`: the standby stopped with SIGSTOP and continued with SIGCONT, always through the test's own child. Until the
  detach each `agora hub user add` waits its 2 s for a standby (Amendment C), so the drill asks for at least 25 writes in the 70 s,
  none slower than 3 s.
- `cold_start`: a hub of blackview's size, synthesized; events are written as the hub stores them and audit rows are linked as late.
- `full_takeover`: the takeover above, A killed right after the revocation.
- `lose_nothing_with_semi_sync`: `#[ignore]` until 4d. It asserts that no node-produced event is lost and that the revocation holds.

How part A differs from the plan above:
- The board's load comes from an agent's mesh endpoint (`task_create`, then `task_claim`, tried every 100 ms) rather than a window
  client, and the mesh's own rate limit (`mesh.rate_limited`) holds it to about 60 edits per run. The agent is the fake agent holding,
  and the drill speaks through its relay, which runs the node's `agora mesh stdio` inside the agent's process tree (ADR-0158: the node
  answers a process outside it `mesh.outside_agent`, which left the drill with no board edits from t-2445 to t-3507).
  `stream_and_feed_lag` fails when no edit got through or one failed for another reason.
- The machines follow B by `agora node follow FILE`; discovery is not exercised here.
- B listens where its host name resolves, since a record never carries a loopback address.
- The machine forgotten with `--refuse-return` is stopped first, because an online machine cannot be forgotten.
- `AGORA_DRILL_KILL_AFTER_MS` sets how long A lives on after the revocation (0 by default, the worst moment).

Its numbers go in section 10 and the commit message.

## 10. Measurements (to fix ADR-0086's numbers)

On blackview, with the drill's load and with a hub of the size blackview's own reaches: the stream lag (median, p99), the feed's time
and bytes per round, a machine's buffer growth while acknowledgements wait for the standby, the extra CPU and memory on the hub per
standby, `standby.db` size against `hub.db`, and the snapshot's time for that size. Budgets (ADR-0022): replication runs off the node
loop and the store's lock; no allocation per terminal frame (terminal bytes are never stored, so never replicated).

**Measured (2026-12-03, before any replication code).** Two sources: blackview's live hub, read only (a read-only SQLite connection
and SQLite's online backup into a private copy; the service was not touched), and `crates/agora-hub/tests/replication_measure.rs`
(release build, blackview, on that copy as it is and with its events and audit rows made ten times as many).

| | blackview's hub (21.5 days of history) | ten times that |
|---|---|---|
| `hub.db` | 45.9 MB (+4.3 MB WAL): `audit` 25.2 MB, `events` 17.3 MB, the rest under 0.3 MB | 397 MB |
| Rows | 126,275 events (avg 102 bytes, max 32 KB); 288,754 audit rows; every other exported table under 25 rows | 1.26 M events, 2.89 M audit rows |
| Load, last 24 h | 14,784 events (peak hour 1,318, peak minute 66, peak second 30); 27,110 audit rows (75 % `TerminalInput`) | |
| First copy (`export_to` + `verify`) | 0.48 s + 0.12 s, 45 MB | 3.99 s + 1.15 s, 393 MB |
| Catch-up read (`events_after`, pages of 1000) | 2.6 M events/s | 2.6 M events/s |
| Apply, one transaction per event | 12,100 events/s | 12,300 events/s |
| Feed digests, every table but `events` and `audit` | under 1 ms | under 1 ms |
| Feed digest of `audit` whole | 227 ms | 2,181 ms |

What they say:
- **The stream has room to spare.** A standby applies at least 12,000 events a second one transaction each (a batch per frame is
  faster), against a peak of 30 a second and a mean of 0.17: the lag is the network and the batching, not the work. A machine's
  buffer holds at most the lag times its rate while acknowledgements wait for the standby: a few events at blackview's peak.
- **`audit` must go by its tail** (section 4): digesting it whole every round costs 0.2 s now and 2.2 s at ten times the history,
  and it grows fastest. Without it, a round costs under 1 ms.
- **The first copy takes seconds**: under a second for blackview's hub, about 5 s at ten times, plus the transfer (about 1 s and 8 s
  at 50 MB/s).
- **The copy grows with the hub**: about 2 MB a day on blackview (0.75 GB a year), most of it audit rows of terminal input; nothing
  trims the log or the audit today. That is the hub's own growth (a standby only mirrors it), noted as a follow-up for the audit.

**Measured again (2026-12-04, after t-947 slices 1 and 2: the audit hash chain and the standby grant).** Blackview's live hub copied
the same way (read only, by SQLite's online backup into a private 0700 folder; the copies were deleted afterwards), then the
measurement on that copy as it is (schema 25: 325,681 audit rows, 146,350 events, 53.5 MB) and with its events and audit rows made ten
times as many, each scaled before any store opened it so migration 26 ran over all of it (`replication_measure.rs`, release build;
blackview at load 3 to 5):

| | blackview's hub (as is) | ten times that |
|---|---|---|
| Migration 26 (linking every audit row, once, at the first start of the new version) | 1.27 s | 12.1 s |
| `hub.db` after it | 71.9 MB (+18.4 MB, 56 bytes per link) | 650 MB (+185 MB) |
| `agora hub audit verify` (the whole chain) | 0.71 s, 456,000 links/s; no rise of the process's peak memory | 6.8 s, 476,000 links/s |
| Import's copy and check (`copy_for_import`, which now verifies the chain) | 1.11 s | 10.5 s |
| First copy (`export_to` + `verify`) | 0.83 s + 0.18 s, 72 MB | 7.05 s + 1.79 s, 646 MB |
| Catch-up read (`events_after`, pages of 1000) | 2.4 M events/s | 2.1 M events/s |
| Apply, one transaction per event | 8,650 events/s | 9,400 events/s |
| Feed digest of `audit` whole / `audit_chain` whole | 259 ms / 135 ms | 2,596 ms / 1,366 ms |
| Feed digest, every other exported table | under 1 ms | under 1 ms |

What they add:
- **Both new costs grow with the history, and both are small at blackview's size.** Migration 26 takes a little over a second once,
  verify under a second; at ten times the history, 12 s once at the hub's start and 7 s for a verify. Nothing needed changing.
- **The chain makes the hub's file about a third larger** (56 bytes per audit row, and two links for a command that waits for its
  answer): about 3 MB a day more on blackview at 27,000 audit rows a day, most of them terminal input. K14's roll-up of terminal input
  (one row per terminal and minute) cuts both the rows and their links.
- **`audit_chain` goes by its tail too** (section 4): whole, it costs about half of `audit`. With both by their tails, a feed round
  stays under a millisecond.
- **The first copy is larger and slower in proportion**: 8.8 s of work for a hub ten times blackview's (it was 5.1 s), still under the
  10 s proposed below, with less room; the transfer comes on top (about 13 s for 650 MB at 50 MB/s).
- **The standby grant adds nothing measurable**: one hub event per owner's change.
- **Still to measure, with step 4's code and drill:** a machine's buffer while acknowledgements wait for the standby, the hub's CPU and
  memory per standby, `standby.db` against `hub.db`, and the snapshot's time on a real wire.

**Measured with the hub's replication server (2026-12-04, t-947 slice 4b).** Blackview's live hub copied read only by SQLite's online
backup into a private 0700 folder (deleted afterwards), as is (73 MB once migration 26 ran: 149,094 events, 328,058 audit rows) and with
its events and audit rows made ten times as many (660 MB); `crates/agora-hub/tests/replication.rs`, release build, blackview at load 1.7.
The lag and the check in-process (`server/replica/tests.rs` `stream_lag`, `check_cost`), a standby over an in-memory connection.

| | blackview's hub | ten times that |
|---|---|---|
| A feed round (22 tables digested on the reader as their rows go by; a changed table read once more, whole) | 1.0 ms idle, no rows held; 1.5 ms after one change, which sends that table whole (`settings`, 265 KB) | 0.9 ms idle; 1.6 ms after one change |
| The audit tails read from the start (the most rounds ever read) | 656,116 rows and links, 64 MB, 0.43 s | 6.56 M, 558 MB, 4.1–4.4 s |
| The stream, read and encoded | 1.35 M events/s (17.6 MB) | 1.2–1.3 M events/s (181 MB) |
| The snapshot, made from a reader | 0.76–0.85 s, 73 MB | 6.8–8.1 s, 658 MB |
| The hub's writes meanwhile (a write every 2 ms on its own connection) | median 0.03 ms, p99 0.1–0.2 ms, slowest 10–23 ms (0.1–0.3 ms without a snapshot) | median 0.03–0.04 ms, p99 0.1–1.1 ms, slowest 57–61 ms (0.1–0.3 ms without) |
| WAL growth while the snapshot's long read runs (from an emptied WAL) | 1.5–1.7 MB, all taken back by the next checkpoint | 4.1 MB, all taken back |
| Stream lag, from stored on the hub to received by the standby | 30 events/s: median 25–26 ms, p99 51 ms; 2000 at once: median 54–56 ms, p99 107 ms (0.18 s for all) | |
| The grant check (before every frame, at least every second) | 61 µs idle, 66–71 µs with a writer on the hub's connection without pause (slowest 0.3–1.1 ms); the hub's connection never taken | |

What they say:
- **Reading off the hub's connection was the change that mattered.** `backup_to` made its `VACUUM INTO` while holding the hub's
  connection: a snapshot made that way would have stopped every write of the hub for 0.8 s at blackview's size and 7 s at ten times.
  From a reader of its own, the hub's writes go on at their usual median; the slowest ones during a snapshot (10–60 ms) are the disk
  shared with the copy being written, and come only when a standby needs a snapshot (a new standby, or one whose copy cannot be
  continued).
- **A feed round stays near a millisecond** at both sizes, as section 10 expected once `audit` and `audit_chain` go by their tail.
  `settings` is the largest table it sends whole (265 KB), on any change of a setting.
- **The lag is the 50 ms look for new events plus sending**: 26 ms at the median at blackview's peak rate, well inside the 5 s of
  Amendment B, change 3.
- **The long read costs only WAL space while it runs** (a few MB at ten times blackview's size, taken back by the next checkpoint).

**The shared board kept by card (t-3461, store version 27).** The hub keeps a shared board's record as a header at
`board.<project>` (the record with no cards, behind a mark that is not JSON) and one `settings` row per card at
`board-card.<project in hex>.<task id>` (`crates/agora-hub/src/board_cards.rs`). The store reads the record back byte for byte, so
nothing above it (the board, `board_recover`'s export and its hashes, backups) sees a change; a record that would not go back together
byte for byte is kept whole. A change writes the header and the cards that changed, in the same transaction as before (ADR-0040). Since
t-19419 the hub knows which cards those are and builds no others, as long as the rows are still what its own last write left; after any
other write of them, by itself or by another process, after one that failed and after a start, it writes the whole record once. When
it knew the rows and still had to, the log says `store.board_written_whole` with the reason, at most once an hour.
Measured on a copy of blackview's hub (2026-12-06): the 590 KB record became 391 card rows (the largest 3.7 KB) and a 2.7 KB header;
opening the copy with its migration took 9 ms (release build); one card's change writes about 4.3 KB (that card and the
header, whose `through` moves) instead of 590 KB, and takes 1.5 ms at the median instead of 4.9 ms; reading the record put together
takes 0.23 ms. A row whose bytes stay is not written again. The feed still sends `settings` whole when it changes
(now about 425 rows, the largest 3.8 KB), so no row comes near a frame (t-2319 E1); sending only the changed rows is the delta of the
[settings delta supplement](../reviews/2026-12-06-replica-settings-delta-schema-supplement.md). A hub of store version 27 refuses a
standby of version 26 with `hub.standby_schema` (its machine says its copy is in another format and to update Agora), and a standby
refuses a snapshot of another version, until its machine is updated, as with every store version.

**Measured with the standby (2026-12-04, t-947 slice 4c1).** The standby's side in-process against the hub's server
(`standby_client/tests.rs` `standby_lag`, `standby_of_a_real_hub`, release build) and with real processes
(`crates/agora/tests/hub_standby_replica.rs` `standby_cost`); blackview's live hub copied read only by SQLite's online backup into a
private 0700 folder and deleted afterwards; blackview at load 1.9 to 2.4.

| | |
|---|---|
| End to end, from stored on the hub to committed on the standby | 30 events/s: median 26.5 ms, p99 51 ms; 5000 at once: all committed in 0.59 s (8,500 a second), median 59 ms, p99 143 ms |
| A cold standby of blackview's hub (snapshot made, sent, checked and installed) | 1.11 s; `standby.db` 73.3 MB against `hub.db` 73.7 MB (+18.6 MB WAL) |
| The hub's cost per standby, nothing happening (60 s each) | CPU 0.15 % of a core without a standby, 0.37 % with one following; RSS +3.9 MB |
| The standby process | RSS 15 MB; CPU a few clock ticks a minute |

What they add: the copy is the hub's own size (the export's tables; the hub's WAL aside), a new standby is ready in about a second
at blackview's size, and the lag a machine's buffer has to cover (section 6) is the hub's 50 ms look plus the standby's commit.

**Measured with the drill (2026-12-04, t-947 4f part A: async, before 4d).** `crates/agora/tests/takeover_drill.rs` with real
processes (release build) on blackview. The load average is given for each run; the release builds between runs raised it.

| | |
|---|---|
| Stream lag under load (45 s: 57 positions/s from 3 machines' agents, the board and users; load average 1.6 → 2.6) | median 20 ms, p99 60 ms, slowest 1.8 s (an earlier run at 1.7 → 12.5: median 20 ms, p99 63 ms, slowest 0.6 s) |
| Feed lag, a user added on the hub until it is in the copy (90 users) | median 2.6 s, p99 4.8 s, slowest 4.8 s; the earlier run: median 2.7 s, p99 **5.08 s**, slowest **5.4 s**, above the proposed 5 s |
| Stall (load average 1.7 → 1.3) | detached 66 s after SIGSTOP; the hub's writes went on (70 users, median 5 ms each); caught up 1.4 s after SIGCONT |
| Cold standby of a hub of blackview's size (150,000 events, 330,000 linked audit rows, 57 MB; load average 1.3) | snapshot made, sent, checked and installed 1.1 s after the standby started; `standby.db` 56.8 MB; the next table change 4.8 s later (one feed round) |
| Takeover (A killed 0.1–1 s after the revocation; load average 2–3; three runs) | RTO (the command until both machines are online on B with their agents) 1.0–1.8 s; hub-produced events lost 0; table changes lost 0; node-produced events lost 0; `hub audit verify` links across the epoch; the old hub, started again, stepped down on a machine's proof 9.8–17 s later and serves nobody |
| The revocation (a machine forgotten and refused its return) | **lost when A died within the feed round after it** (the refused machine came online on B); **held** when A lived 7 s on (`AGORA_DRILL_KILL_AFTER_MS=7000`) |

What they say:
- **The feed's worst case is one period plus the transfer.** A table change waits for the next round and then for its transfer: at a
  5 s period the slowest change landed just above 5 s (one run measured 5.4 s). Two options were weighed: (a) a shorter period, or
  (b) a bound restated as "one feed period plus transfer". **Decided (agent-113): (a), a 4 s period**, which keeps Amendment B's
  "small tables at most 5 s" true. Measured at 4 s on blackview, release build:
  - the drill's feed lag (90 users, load average 1.2 → 1.1): median 2.2 s, p99 3.8 s, slowest 3.8 s. Stream lag unchanged: median
    20 ms, p99 60 ms. The drill now fails above 5 s.
  - The hub's CPU with one standby following and nothing else happening (`standby_cost`, 60 s each): 0.38 % of a core at 5 s (load
    average 4.5 at the start), 0.40 % at 4 s (load average 1.0). The difference is one clock tick in 60 s, within the method's
    resolution and in line with a round's 1 ms (slice 4b) four times a minute more. Without a standby: 0.17 % both times.
- **A revocation goes by the feed, so asynchronously it can be lost.** Removing or refusing a machine is a change to a fed table, not
  to the stream. A hub that dies within the round after it loses it, and the removed machine comes back on B. This is section 2's
  "revocations lost: 0 while a standby is attached", which needs 4d's completion that waits for the standby (and the feed at once after
  a security change, not built yet). The drill's `lose_nothing_with_semi_sync` asserts it, `#[ignore]`d until then.
- **The drill found a bug, fixed with it.** The copy kept the events but not each producer's numbering (`producers` came only by the
  feed). A copy taken over under load numbered its machines behind their events, so every machine's resent events failed on the copy's
  UNIQUE (producer, seq) and no machine came back. Three changes fix it, and the takeover now completes in about 1.5 s:
  - `append_replica` raises the numbering with the events, once per producer and batch;
  - a feed round never lowers it, and never raises it past the copy's own events (F2400, section 4);
  - an import raises it to its events and never lowers it.
- **Asynchronously nothing a machine produced was lost** in these runs: each machine's buffer resent what B lacked. 4d makes that a
  guarantee rather than an outcome.

**Measured with semi-synchronous replication (2026-12-04, t-947 4d-1 to 4d-3 and the flush wake).** The drill and the in-process
benches, release build, blackview; the load average is given for each run.

| | |
|---|---|
| Stream lag under load (60 positions/s; load average 2.9 → 2.6) | median 20 ms, p99 60 ms: unchanged by 4d |
| A machine's buffer while its acknowledgements wait for the standby (stored on the hub, not yet acknowledged) | median 1, p99 13, at most 16 events at 60 positions/s |
| The same during a 60 s standby stall (SIGSTOP; an agent started every second on the machine; load average 4.4 → 2.8) | at most 470 events held; 6 three seconds after the detach at 60.3 s (released at once); the standby caught up 1.7 s after SIGCONT |
| What waiting for a standby adds to a security change's or an approval decision's answer (500 answers, a live standby) | median 4.9 ms, p99 6.0 ms, slowest 14.9 ms; 51.8 / 54.4 / 68.7 ms before the flush wake; none timed out |
| A machine revocation's answer end to end (`hub machines forget --refuse-return`, the CLI process included) | 89–105 ms |
| Takeover with A killed 0.2 s after a revocation (three runs) | RTO 1.2–1.4 s; node-produced events, hub-produced events and table changes lost 0; the revocation holds on B (it did not before 4d-3) |
| The hub's idle CPU with one standby following (60 s) | 0.22 % of a core (0.10 % without a standby); 0.40 % before the feed's `data_version` look (4d-1) |
| A feed round on an unchanged database | 2.7 µs (one pragma); 608 µs before |

What they say:
- **Semi-synchronous replication costs a few milliseconds where it waits and nothing where it does not.** A security change's answer
  waits about 5 ms; the stream, the feed and the idle hub are as before.
- **A machine's buffer is the replication lag, not more**: a few events normally, and at most a minute's worth during a stall (the
  machine's 64 MiB durable buffer holds far more), released at the detach.
- **The drill's "lose nothing" holds**: `lose_nothing_with_semi_sync` (node-produced events lost 0, a revocation completed on A refused by
  B) passes.

**Proposed numbers for ADR-0086 section 2**, in Amendment B (Proposed) so the maintainer decides them with decisions 1 and 4; the
Accepted section stays as it is until then:
- RPO: node-produced events 0; revocations, device removals and approval decisions 0 while a standby is attached (2 s wait), as the
  ADR says; other hub-produced events at most **5 s** (expected under 1 s; the drill fails above 5 s); the small tables at most **5 s**
  instead of 30 s: a feed round costs under a millisecond once `audit` goes by its tail, so it runs every 4 s (built: one period plus
  the transfer stays under 5 s, measured by the drill), and at once after a security change (4d).
- First copy (a new standby, or one past its detach): under 10 s for a hub ten times blackview's.
- RTO (manual): unchanged at about 60 s until the drill measures it.
- Detach after 60 s without an acknowledgement: unchanged.

## 11. Decisions

1. The standby uses its node's own certificate and an owner-signed standby grant, not a new `hub-standby` certificate usage (section
   2). **ADR-0086 Amendment B, Proposed: the maintainer decides.** agent-113 agrees technically.
2. The feed carries rows in schema messages with a per-table digest, not SQLite files (section 4). **Agreed** (agent-113,
   2026-12-03), within the ADR.
3. "Apply again" stays out of step 4 (section 8). **Agreed** (agent-113, 2026-12-03), within the ADR.
4. The audit hash chain (ADR-0086 open question 7) is built first, as its own change, so the drill can also check that the chain links
   across the takeover. **ADR-0086 Amendment B, Proposed: the maintainer decides.**
5. The schema of section 5: its shape is fine (agent-113); it follows decision 1, so it waits for Amendment B.

## 12. Build order (each one commit; hub, node and schema ones reviewed before main)

1. The audit hash chain (if decision 4 says first).
2. Schema (section 5) with fixtures; `check-schema`.
3. The standby grant: window card, `agora hub standby allow|withdraw`, hub storage and audit.
4. The hub's replication server: snapshot, event stream, table feed (digests), acknowledgements; detach on stall.
5. The standby process: `agora hub standby run|enable`, `standby.db`, `agora status`. **Built** (t-947 slices 4c1, 7edc62d22, and
   4c2: the standby is a role of the machine beside the hub and the node, started by `agora` and at login, stopped by `agora down`,
   shown by `agora status` and `agora doctor` from its files only).
6. Semi-synchronous completion and replication-aware acknowledgements. **Built except 4d-4** (t-947 4d):
   - 4d-1: the hub's replication state (which standbys are attached and what they acknowledged), a flush that runs a round at once, a
     feed round that reads no table when nothing was committed, and `ReplicaTable.round_last` (a round counts as applied only once its
     last frame is committed) (built; the flush wakes the producers at once);
   - 4d-2: a machine's acknowledgements wait for a standby (built);
   - 4d-3: a security change completes once a standby holds it (built);
   - 4d-4: the window says how the standby machine follows (`StandbyFollowingChanged`: hub side built, section 6; the web side next).
7. `agora hub takeover --from-standby`. **Built** (t-947 slice 4e, section 7).
8. The drill, the stall and cold-start cases, the measurements; ADR-0086 "Built" and its numbers fixed. **Built** (t-947 4f part A and
   4d-5: `takeover_drill.rs`, section 9; the numbers in section 10). ADR-0086's "Built" section and its fixed numbers wait for the
   maintainer.
