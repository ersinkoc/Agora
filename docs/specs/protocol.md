# Protocol specification (draft)

Status: draft. Message names are normative once published in `schema/`; this document explains semantics.
Encoding and transport: ADR-0009, ADR-0010, ADR-0011.

## 1. Connection lifecycle

```
connect (WSS + mTLS for nodes, session token for clients)
  → Hello      { role, protocol_generations[], capabilities[], build, locale? }
  ← Welcome    { chosen_generation, capabilities[], peer_id, server_time, person_role, hub_epoch, person_id }
  → Resume     { last_acked_seq? }         (nodes and clients reconnecting)
  ← ResumeOk   { from_seq }  |  ← SnapshotRequired
  → SnapshotRequired                       (node only, when it no longer has from_seq; ADR-0054)
  ... streams ...
  → / ← Ping / Pong: a node pings every 10 s (15 s before ADR-0070), a window every 15 s; the hub answers each Ping at once
           with a Pong carrying the same payload. While the store does not answer for a node's event or call, the hub pings
           that node every 10 s, never an idle link; a node need not answer, any frame is a sign of life (t-13529). The certificate check of an
           open link (every 10 s) waits for the store without holding the link up: no answer yet is no "yes", and the first "no" ends
           the link; an answer that is an error keeps it, with a line in the log (#558). Deadlines (ADR-0070, docs/design/observability.md): the hub closes a node
           connection silent for 25 s; a node drops a hub link silent for 25 s; a window one with no answer within 10 s; the hub
           asks a quiet window with a WebSocket ping (not a frame) and closes one without a sign of life for 90 s (a terminal client: 10 min)
  → / ← Goodbye { reason_code }
```

`SnapshotRequired` (control stream 0, kind 4, empty payload) is direction-neutral (ADR-0026): the sender cannot replay from
the requested point. From a node it means the events from the hub's `from_seq` up to its oldest retained event are gone; the
node sends it before any further event and the hub takes the node's next new event as the new base (section 3, ADR-0054).

**A window's connection** (the web window, the terminal client; ADR-0106). A window sends no `Hello`: it opens with
`Subscribe` on the events stream ("Hub service" below). Since ADR-0106 the hub's first frame to it is an unasked `Welcome` on stream 0, before
the snapshot or any event, whose `person_role` (`PersonRole`: `OWNER`, `MEMBER`, `VIEWER`) is the role of the person the window signed
in as (ADR-0049), from the same access the hub checks every command against. A hub not in team mode sends `OWNER`. Nothing was
negotiated, so `chosen_generation` is the hub's generation (1) and `peer_id` is empty. `capabilities` advertises hub features available to windows. The value holds for the
connection: the hub ends a connection whose role or grants changed (checked once a second and on every command), and the window
reconnects into a new `Welcome`; no event carries a role change. It is a hint for what the window shows and asks, never a permission:
the hub still checks every command. A window that gets something else first is talking to an older hub (`PERSON_ROLE_UNSPECIFIED`) and
keeps its earlier behaviour (learning the role from a refused `PairStatus`); an older window ignores the frame, as it ignores every
control frame it does not use. A node's `Welcome` (the answer to its `Hello`) leaves `person_role` unspecified.
Since ADR-0106 Amendment A (t-6367) the window's `Welcome` also says who: `person_id` (7) is the hub's id for that person (ADR-0049;
`owner` for a session that names nobody), the id a `PersonMessagePosted.person_id` names, so a window files the person's own Team chat
posts as theirs after a reload and in a second window, not only the posts it wrote itself. Like the role it holds for the connection
and is a hint, never a permission. A node's `Welcome` and an older hub's leave it empty; a window then keeps its earlier behaviour (only
the posts it wrote on this connection are its own).

Roles: `node`, `client`, `adapter`. Capability names are lowercase dotted strings (`terminal.raw`,
`terminal.cells`, `acp`, `mesh`, `files.watch`). Unknown capabilities are ignored. There is no JSON framing on the network links
(ADR-0010 amendment, t-6773): scripts get JSON from the CLI's `--json`.

**A policy offer changes while a link is up (node → hub, no wire change).** A node's `Hello` says what its policy offers at that dial
(installs, an agent's own updater, new folders, clones, `flow`, GitHub reads, a restart from the window), and the hub treats that
as what the node offers until the next `Hello`. So a node that sees one of those offers differ from the one it dialled with, on a
link the hub took and that has been up 30 s, ends it and dials again at once; the new `Hello` says the new offers. Nothing is
sent on the old link, nothing waits for the backoff, and a change made while a handshake is in flight is seen after it. The wait
bounds the redials to one per 30 s however often the policy file flips. A write that changes nothing offered costs nothing. Agents,
terminals and buffered events are untouched (the node runs on, and resumes by the usual `Resume`).

## 2. Envelope and streams

Every frame: `{ stream_id, kind, seq?, payload }`.

| Stream | Purpose | Ordering | Reliability |
| --- | --- | --- | --- |
| 0 control | handshake, ping, flow control | ordered | reliable |
| 1 commands | request/response RPC (`request_id`) | per request | reliable, idempotency key |
| 2 events | node/hub facts | ordered, `seq` per producer | at-least-once, replayable |
| 3+ terminal | one per subscribed terminal | ordered | best-effort; resync by snapshot |
| 3+ file | file transfer | ordered | reliable, chunked |


WebSocket mapping (ADR-0011, `agora-hub::transport`): one binary message carries exactly one encoded frame; a message
with trailing bytes, a partial frame, or a text message is a protocol error. Messages larger than the payload limit
plus header are refused by the WebSocket layer before they are buffered.

## 3. Events (node → hub, hub → client)

Events are immutable facts. Each producer numbers its events (`seq`); the hub applies an event at most once
per `(producer_id, seq)` and acknowledges the highest contiguous `seq`. Nodes keep unacknowledged events on
disk while disconnected.

Node buffer (`agora-node::event_buffer`): an append-only log of checksummed records plus an atomically replaced ack
file. A torn tail from a crash is truncated on open. After a reconnect the node replays everything after the
hub's ack, in order. One log holds the events of one producer, named in the `producer` file beside it: when the node starts under
another id than that file names, or (for a log from before the file) any retained event, acknowledged or not, names another
producer (it ran as `local` before it was enrolled, was enrolled again under a new id, or runs un-enrolled again), it never
replays them. It renames the log to
`events.<old id>.<unix seconds>.log` (and its ack file to `.ack`) in the same folder, never deleting it, starts a fresh log
numbered from 1, and says so in its output (`cli-node-events-set-aside`). The hub would refuse them anyway (section 3, hub node
session). ADR-0212: the log also belongs to one hub, by its CA. The `hub-ca` file beside it holds the CA's fingerprint on its first line.
Before every dial the node compares it with the CA it is about to trust. Another one means another Agora: the node renames the log to
`events.hub-<fingerprint>.<unix seconds>.log` (and its ack to `.ack`), starts a fresh one and announces what is true now, led by
`NodeOnline`, without the agents that had ended, the approvals that were decided and the cards of its own board that were finished (the
ids of those cards are the file's other lines, so no later start states them either). A takeover's record the owner signed keeps the
log (ADR-0086). The hub is never asked. If the old log cannot be set aside or the file cannot be written, the node does not dial
(`link.record_not_set_aside`). With no such file (a log from before this) the node writes the CA it pins and sets nothing aside.
The log is size-capped (oldest events dropped first). An event the disk refuses (a full disk) waits in memory with
everything after it, at most 4 MiB, and is numbered and written, oldest first, once there is room; it is sent only then (t-13332). Past
that bound the oldest go, and once the rest is written the node announces what is true now, led by `NodeOnline`; those that went, and
what waits in a node that ends before there is room, are in no record, which the hub is not told. An acknowledgement that cannot be
written does not end the link: the one before it stays. The link's thread never waits for the disk (t-13496): events are read, and
acknowledgements written, beside it, one at a time and only the newest of those that came meanwhile. The log is free while the ack file
is written, and nothing is reclaimed for an acknowledgement before the file holds it; a node that ends in between keeps the older one,
and the hub's `ResumeOk` still decides what is sent. If the hub asks for events the node no longer
has (unacknowledged events dropped by the cap, or a hub restored from a backup older than what the node has trimmed), the
node resynchronizes instead of stalling (ADR-0054): it appends a resync announcement to its buffer, sends
`SnapshotRequired`, and replays from its oldest retained event. The announcement states facts (ADR-0055): the
`CheckoutDiscovered` and `WorkspaceRegistered` it knows; `NodeTrustedDevices` with the devices it last said it trusts (audit F2041); for each agent running now `AgentWorkspaceBound` where it applies,
`AgentStarted`, `AgentStateChanged` with its current state and where it came from, `AgentSessionReported` when known and
`TerminalOpened` when it has one; for each agent of this process that has ended `AgentExited` with the last exit code the node recorded for it
(`i32::MIN` when none was) and `TerminalClosed` when it had a terminal; `ApprovalResolved` again for the last 256 approvals
resolved in this process; then `ApprovalRequested` for every approval still waiting, oldest first, each with the `at_ms` at which it
was asked (an older node says them by their ids, with the time of the announcement). It begins with `NodeOnline` only when
the node's last `NodeOnline` (its process start, or an earlier announcement's) is in the lost range, at or after `from_seq`
and before the oldest retained event; then the agents before it really died, and the announcement names only what runs now
(no ended agents, no resolved approvals), as after a restart. If the hub has that `NodeOnline`, or the replay delivers it,
the hub already reset what came before it, so the announcement leaves what the hub knows of running agents in place: their
view never shows them as ended, and their shared-board tasks and leases stay theirs. If the announcement itself pushes that
`NodeOnline` out of the buffer under the cap, a full announcement led by `NodeOnline` follows it. The cap never drops an announcement (this one, a start's or a
catch-up's) the hub has not acknowledged, only what came before it, so one larger than the cap (many running agents) is still
sent whole; what comes after it may grow to one more cap before that hold is given up, so the buffer stays within the
announcement plus one cap (t-2866). The hub applies the
retained events and then the announcement, so it ends at the node's present state; the re-stated `AgentExited`,
`TerminalClosed` and `ApprovalResolved` change nothing the hub already had, and the board's next call releases the work of
agents that ended. The lost events stay lost and are recorded as such (store, log, audit trail), never silently. Limits: a
managed working copy created inside the lost window (`WorktreeCreated`) stays missing from the hub's list, and resource
reports and git status are not re-announced (the next report or change brings them back); the hub's usage counters for
agents that still run start again from the announcement. Terminal bytes never enter this log.

Hub store (`agora-hub::store`, ADR-0014): SQLite in WAL mode behind an `EventStore` trait. `append(producer, seq, ..)`
returns `Applied` (stored, with a global position), `Duplicate` (already applied, ignored) or `Gap { expected }` (not the
next event; nothing stored, the node replays from `expected`). `append_resync(.., resync_at_ms)` is the same for a node's first
event after `SnapshotRequired`, except that an event above the next number is stored too: in one transaction the producer's
numbering moves to it and the skipped range `(producer, from_seq, to_seq, at_ms)` is written to the internal `resyncs` table
(`Resynced { pos, from_seq, to_seq }`). It never moves backwards: at or below the ack is a `Duplicate`. `acked(producer)` is
the acknowledgement to send back. Clients page the log by global position. Payloads are opaque encoded events.

Hub node session (`agora-hub::session`): a state machine over decoded messages, independent of transport and framing.
The producer id is the node's authenticated identity; an event naming another producer is `protocol.producer_mismatch`
(`node_id`, `producer_id`).
An event whose body names a node (its `node_id`) must name that producer, or it is `protocol.invalid_message` (field `node_id`);
`NodeLink`, `NodeForgotten` and `AgentForgotten` are written by the hub only, and one from a node is `protocol.invalid_message`
(field `node_link`, `node_forgotten`, `agent_forgotten`). Threat model T19.
When the hub ends a node's connection because the node broke the protocol (such as
`protocol.producer_mismatch`), it first sends a WebSocket close (code 1008) whose reason is the stable error code, logs
`node refused: <node> <code> <params>`, and reads until the node's side of the close (at most 5 s) so the reason is not lost
to a reset; the node's link reports it as `Refused(<code>)` in its log. A close reason is transport framing, not a schema message:
a peer that does not look at it sees an ordinary close. Order is `Hello` (role must be node) → `Resume` → events. The hub answers `Resume` with `ResumeOk { from_seq }` where
`from_seq` is one past what the hub already holds, regardless of what the node claims. Each event yields `Applied`,
`Duplicate` or `Gap { expected }`. After the handshake the node may send `SnapshotRequired` (before it is
`protocol.invalid_message`): then its next event with a `seq` above the hub's ack becomes the new base, once, and yields
`Resynced` (or `Applied` when it is the next number anyway). Events at or below the ack stay `Duplicate` and do not use it up;
a `SnapshotRequired` not followed by such an event changes nothing, and it does not carry over to the next connection. The
hub logs a resync (`node resync: <node> skipped <from>..=<to>`) and writes an audit row (`who` = `hub`, action
`node.resynced`, the node, outcome `<from>..=<to>`). `NodeOnline` in the hub's view ends that node's running agents and drops
its waiting approvals and its terminals; a resync announcement then re-adds what still runs. A node that takes up agents its terminal
holder kept (ADR-0079, ADR-0093) re-adds each right after its start `NodeOnline` the same way (`AgentStarted`, `AgentStateChanged`, the
session it knew, `TerminalOpened` for a terminal agent; `docs/specs/holder-link.md`). Both say `AgentStarted.same_process`, so the hub
keeps the agent's counters (section "A kept agent's counters", ADR-0104).

Under ADR-0124, startup lists the holder processes already taken up in `NodeOnline.retained_agent_runs`. A resync led by
`NodeOnline` lists live processes it will reannounce. The hub reads at most 1,024 entries and checks each local agent ID
(up to 256 bytes) and 16-byte run ID against the authenticated node's previous agent record. It keeps the exact pending
handoff claim, and every other claim that run made (Amendment A), while the same run reannounces, and accepts that agent's board
calls after `AgentStarted`. Empty evidence,
a replacement or a later end follows ordinary claim cleanup. Windows never receive the evidence.

Under ADR-0039 Amendment D, every `NodeOnline` also names the node process's run, `process_run_id`: 128 random bits made once
when the process starts, as 32 lowercase hexadecimal characters, the same in each resync announcement of that process. The hub
ends a node's legacy retirements (`LegacyTaskRetired`) only when a valid run follows a different known one; a repeated run, a
missing or malformed one (an older node) and the first one seen keep them, live and on replay. A legacy `BoardJoin` is answered
only once the hub has acknowledged the process's last `NodeOnline`, so an import's retirement always follows that start. Windows
never receive the run, and snapshots do not hold it.

Under ADR-0157 Amendment A, `NodeOnline.missing_projects` (12) lists the folders the node was told are its projects (`--project`,
`node_projects`) but could not open at that start (not a git checkout with a commit), as it was given them and in that order: at most
64 entries of at most 4,096 bytes each, and the hub drops a longer entry and the rest past 64. It is replaced at each start and each
resync, never otherwise, and `NodeSnapshot.missing_projects` (28) is the hub's copy from the node's latest start. A folder may name
the machine's user and projects outside a window's grant, so only the owner's full window receives either: the hub clears the
event's list for every other window, an owner's device limited to some projects included (`redact_account`, live and replayed
alike), and leaves the snapshot's empty there, with no short form. No capability: an older node sends nothing, an older
hub drops it and an older window ignores it, which all read as none missing. The node fills it at each start, and the hub keeps it
within the caps (`agora_protocol::missing_projects_kept`), in the event it sends the owner's full window too. Golden fixtures:
`schema/fixtures/missing-projects/`.

Under ADR-0151 Amendment A, `NodeOnline.root_step_build` (13) and `root_step_command` (14) say that one step as administrator is left
on a machine whose login services run the root-owned copy of the program (the root step): the version `agora update` installed for
the person, and the exact command that installs it for the services (the note that update left, `<home>/update/root-step.json`). The
node sets them only while it does not run that version, and `NodeSnapshot.root_step_build` (32) and `root_step_command` (33) are the
hub's copy from the node's latest start. The command is never free text, since the owner pastes it into a shell as administrator:
it is kept only as exactly `sudo install -o root -g root -m 0755 <path> /usr/libexec/agora-step/agora`
(`agora_protocol::ROOT_STEP_PROGRAM`, the root copy's one pinned location), the first path absolute, ending in `/agora`, both made
only of `[A-Za-z0-9._/-]` with no empty, `.` or `..` part, and the build only of `[A-Za-z0-9.+-]` (at most 64 bytes); both or neither, at
most 4,096 bytes together (`agora_protocol::root_step_kept`). The node also requires the second path to be the program the
namespaces profile names, and the hub and the window check the pattern again and show nothing on a mismatch. The command names the machine's folders, so only the owner's
full window receives them: the hub clears both in the event for every other window, an owner's device limited to some projects
included (`redact_account`, live and replayed alike), and leaves the snapshot's empty there. No capability, command or error code:
an older node sends nothing, an older hub drops them and an older window ignores them, which all read as no step left. The window
runs nothing; it shows the command to copy. Golden fixtures: `schema/fixtures/root-step/`.

Under ADR-0151 (t-10724, the maintainer's OK of 2026-12-18), `NodeOnline.agent_namespaces` (15) says whether confined agents get a
user and mount namespace of their own on the machine: `on`, or why not as a code (`profile_moved`: the AppArmor profile names another
program than the one the node runs, first; then the probe's `userns_restricted`, `userns_disabled`, `max_user_namespaces`,
`mount_refused` or `unavailable`); empty when not known (an older node, a system other than Linux). `agent_namespaces_fix` (16) is
the one command an administrator runs to give them back, when the node knows one. `NodeSnapshot.agent_namespaces` (34) and
`agent_namespaces_fix` (35) are the hub's copy from the node's latest start. A code is kept only as 1 to 32 of `[a-z_]`, a newer
node's code included; the fix is never free text: it is kept only beside a code other than `on`, as exactly `sudo <program>
confinement enable-namespaces <program>` (the same absolute path twice, ending in `/agora`, of `[A-Za-z0-9._/-]` with no empty,
`.` or `..` part) or the root step's install above, at most 4,096 bytes (`agora_protocol::agent_namespaces_kept`). Every window that
sees the machine gets the code; only the owner's full window gets the fix (it names the machine's folders), as for the root step.
No capability, command or error code: an older peer reads both as not known. Golden fixtures: `schema/fixtures/agent-namespaces/`.

Under ADR-0041 Amendment C (capability `node.typing.v1`), `NodeTyping` (Event body 129) says how the machine gates typing into its
terminals, as its node applies its own `signed_commands` line: `mode` is `ASKS` (each routed keystroke needs a live grant), `FREE` (no
grant needed; the owner ran `agora node typing free` there, or never listed the class), `TEAM` (gated because a device of the machine is
limited to projects, whatever the line says) or `UNREAD` (gated, with every command that changes something, because the line cannot be
read), and `UNSPECIFIED` is not known. `reason` is set for `UNREAD` only, a code from a closed set (`policy.unreadable`,
`policy.signed_commands_unparseable`), never words. The node is the producer, so the event carries no node id and the hub files it under
the link's own machine. The node says it at its start, restates the last one on every resync, and says it again when the mode it applies
changes (one that gates at once, one that ungates once it applies, read twice in a row), at most one every 2 s. The hub does not trust
the fields: before it stores a row it clears a `reason` that is not code-shaped (at most 64 bytes of `[a-z._]`) or that comes with any
mode but `UNREAD`, so each row stays a few dozen bytes; it keeps only the newest report per machine, and a report of `UNSPECIFIED` leaves
a known mode as it is.
`NodeSnapshot.typing` (29) is the hub's copy of the newest, kept while the machine is offline as the last known; absent, not known. Only
the owner's full window receives `reason`: the hub clears it for every other window that sees the machine (`redact_account`, on the live
fan-out, on replay from the store, on a resync's restatement and in the snapshot alike). It is a report for display only: a window never
changes the mode, never skips asking because of it, and learns that a grant is needed only from `approval.grant_required`.
Golden fixtures: `schema/fixtures/node-typing/`. The arm is gated (`gated_events::GATED`, t-2547): a hub that did not agree on
`node.typing.v1` gets the event without its body. Built: the node offers `node.typing.v1` and says it (t-3922 step 2); the hub agrees
on it, stores a report from a link that did not agree blank, and keeps, clears and shows it as above (t-3922 step 3). A new link knows
no report until the node says it again there: the hub clears it at each new link (its end keeps the last one, as last known), and the
node says its last one again on each new link that agreed, so a machine whose node no longer says it shows none.

`NodeSnapshot.cert_ends_at_ms` (31, t-6183) is when the machine's newest unrevoked certificate ends, read by the hub from its own device
rows, never from what the node says: a renewal's stored certificate gives its own end, an enrollment (whose certificate text is not kept)
its issue plus the lifetime the hub issues every certificate for. The hub reads it as it sends each window's snapshot, to every window
that sees the machine; no event carries it. 0 is not known (an older hub, or a machine with no unrevoked certificate). A window shows
that an offline machine whose certificate has ended needs to join again. Since no event carries a renewal, a client counts an end only
once a snapshot that arrived after that end still holds it. When a held end passes, it asks for one fresh snapshot per machine and end:
the web window by reconnecting (`net/certLapse.ts`), the terminal console by its routine refresh (`agora_tui::cert_lapse`, t-6444).
Golden fixtures: `schema/fixtures/cert-ends/`.

SSH stdio transport (ADR-0011): `agora node stdio` copies the node's local-socket frames to stdin/stdout, so a person or a
tool can reach a node with `ssh host agora node stdio` and no open port. Frames are exactly those of the local control
socket, so whoever speaks them has the owner's own authority there (the routed-command checks, grants included, apply to the
hub's connection only). It is not the hub's path (ADR-0032: the hub reaches an SSH-only node through a tunnel to its own TLS
port); nothing depends on the hub.
Node authentication (`agora-hub::tls`, ADR-0011/0015): the hub's TLS endpoint requires a client certificate issued by
its own CA. The node's id and certificate serial come from that certificate, not from any message; the session's
producer id is that node id. A certificate from another authority, or none, never completes the handshake. Revocation
is checked against the device registry by serial.

Newly issued hub-server and node-client certificates include a non-critical Authority Key Identifier matching the existing CA's
Subject Key Identifier, including a custom identifier in a loaded CA. This supports strict X.509 chain validation
([RFC 5280 §4.2.1.1](https://www.rfc-editor.org/rfc/rfc5280.html#section-4.2.1.1)). CA certificates/keys, node identities,
server names, authentication purposes and revocation checks are unchanged; existing certificates remain accepted by the hub.

Events a node emits (`agora-node::daemon::EventSink`): `NodeOnline` at start (and at the head of a resync announcement when
the hub lost that start, section 3) and `NodeOffline` on a clean stop; a
`CheckoutDiscovered` per registered project; `NodeResources` when the running count changes (not on a timer, so an idle
node is silent; `memory_used_bytes` is the resident memory of every running agent's process tree, measured then and every 30 s
while agents run, and sent again only when it moved by more than a quarter or 256 MiB since the last report; ADR-0136: every report also carries the machine's own figures as last read, `cpu_count`, `cpu_busy_permille` (0–1000 of all CPUs since the previous reading), `memory_total_bytes`, `memory_available_bytes`, up to 8 `DiskUsage` (mount, total, free for this user, whether it holds the node's data or its workspaces) and `workspaces_bytes`; the node reads them every 30 s and also reports when one moved past its step (CPU 5 points, memory 2 % of its total, a disk 1 % of its size or 1 GB, a disk appearing or going, workspaces 1 GB), at most once a minute; zero or no disks means not reported, and the hub then keeps the last figures, which `NodeSnapshot` carries with `resources_at_ms`); and for each agent `WorktreeCreated`, `AgentStarted`,
`TerminalOpened` in that order, then `AgentStateChanged` as the screen changes or the agent reports its state, and on the end
`AgentExited` and `TerminalClosed` (once). `AgentExited.restartable` and `resumable` (ADR-0060 Amendment C; 3 and 4) say that the node still keeps the
ended run and a person may bring it back with `AgentResume`, and whether it holds a session of its own to continue; the hub's `AgentSnapshot.restartable`
(71, with `resumable` 41) carries them until the agent's next start. A node that does not say them offers no restart. `AgentStateChanged.reported` is true only for a state the agent itself gave (through
its ACP bridge or adapter); a state read from the screen, or one the node sets itself (a start, a stop, an end, a crash), is false. A
report of the state the screen already showed is sent again with `reported` true; a node fact that leaves the state as it was (a
stop of an agent that said it was done) sends nothing, except that an `Unknown` the agent gave is sent again with `reported` false
when its process crashes or ends. A stop on request reports exit code `i32::MIN` (unknown), the same
convention as the terminal exit frame. A reader that folds events into a view therefore always sees a workspace before the agent that uses it.

Hub-wide ids: ids in events are local to the machine that made them (`agent-1` exists on every node). The hub's view keys
every entity by `<producer>/<local id>` (`laptop/agent-1`; node ids are limited to `[A-Za-z0-9._-]`, so the split is
unambiguous) and uses that key in what it shows clients and when it routes a command back to the owning node.

Node uplink (`agora-node::uplink`): the node's state machine mirrors the hub's session: `Hello` → `Welcome` → `Resume` (carries
the node's own idea of the ack) → `ResumeOk { from_seq }` (the hub's record decides) → events in batches from the durable buffer.
A gap from the hub rewinds to `expected`. When `from_seq` (from `ResumeOk` or a gap answer) is older than the buffer keeps, the
uplink returns `Replay::Resync` instead of `Replay::Resumed`: it has appended the resync announcement (section 3) and moved its
cursor to just before the oldest retained event, and `uplink_client` sends `SnapshotRequired` before the next event. A later
gap answer for the same point was sent by the hub before it read `SnapshotRequired` and needs no second announcement; at most
one such answer per event sent before the resync is accepted, and one more ends the connection as `Stale` (a hub from before
ADR-0054 ignores `SnapshotRequired`; the node then retries with backoff as before). `Stale` also ends a connection whose next
events the cap dropped while it was sending; the next connection resynchronizes. The hub's ack trims the buffer.

Hub core (`agora-hub::hub`): store, view and subscriber fan-out are one step under one lock, so a subscriber that takes its
snapshot (or backlog) and registers for live events together sees every event once, in order, even while several nodes
ingest. A subscriber that falls more than 1024 events behind is dropped, never waited for; it reconnects with the last
position it saw and gets the backlog, or a snapshot when that position is ahead of the log (a hub restored from an older
backup) or more than 10 000 events or 8 MiB of them behind (`MAX_REPLAY_EVENTS`, `MAX_REPLAY_BYTES`), so what a returning
client costs is bounded instead of growing with how long it was away. The backlog is a fixed range of the log, decided under the hub's
lock together with the registration and read after it, 250 events at a time as they are sent, so no window holds more of it than that
(t-13514). When a node's connection ends without a goodbye the hub records `NodeOffline` itself as producer `hub` (a name no
node certificate can carry), in the same log, so live and rebuilt views agree.

Presence (ADR-0070): the hub also records `NodeLink { node_id, up, reason, generation, last_heard_ms }` as producer `hub`, from
the certificate-authenticated connection only: `up` with reason `opened` when a node's connection is open after the handshake
(a first connect or a reconnect; it resets nothing, unlike the node's `NodeOnline`), and `up = false` with `closed`, `silent`
(nothing for 25 s; the hub closed it) or `replaced` (a newer connection of that node was already registered) when it ends. The hub ends a replaced connection itself as soon as the newer one is registered, so a node still talking on it reads the end and dials again.
`generation` counts the node's connections (1, 2, …, kept across hub restarts); `last_heard_ms` is the hub's clock when it last
received anything on that connection. A reader takes a machine's `online` from its latest presence fact by log position (this
event, or `NodeOnline`/`NodeOffline` from an older hub), ignores a `NodeLink` whose generation is below the node's latest `up`,
never takes `replaced` as offline, and ignores a `NodeLink` from any producer but `hub`; a node that sends one is refused
(`protocol.invalid_message`, field `node_link`). For clients that predate it the hub keeps writing `NodeOffline` when the
current connection ends. A hub that starts has no connection: every node its rebuilt view shows online is recorded offline
before it accepts connections (`NodeOffline`, then `NodeLink { up: false, reason: closed }` for the node's latest generation,
or 0, with `last_heard_ms` the node's last time in the log). An end the store refuses to record (busy, I/O error) is kept in
memory, in order, and written before any later hub fact (so a node that dials again is recorded down, then up, and its new
connection is refused while the end still cannot be written) and by a retry that waits 100 ms, doubling up to 5 s, until the store works (#996); the
machine is shown offline from that write on. The snapshot's `NodeSnapshot.last_event_ms` includes `last_heard_ms`, so it is "last seen".

Channel notices (ADR-0130 Amendment A): `ProjectNoticesSettingsSet` / `ProjectNoticesSettingsGet` (commands 134, 135) save and read the
owner's notice settings of a project (`channel` `#` plus 1 to 32 of `[a-z0-9_-]`, empty for off; a channel that is not one is
`protocol.invalid_message`, field `channel`); the read says `active` and, when not, `inactive_reason` (`review_off`, or `not_shared` once the project is on fewer than two
machines: Review stays on, so the hub checks sharing at each acceptance and writes no notice then). When a report is
accepted on a project whose channel is set and Review is on, the hub keeps a `ProjectNotice` (stable `notice_id` from project, task,
revision and channel; no dispatcher or reviewer) in the acceptance's own transaction and records the content-free `ProjectNoticesChanged
{ project_id }` (event arm 98, hub only); `ProjectNoticesPage` (136) reads them oldest first after a cursor, at most 50 a page, `more`
when others follow. The hub keeps the rows for 30 days, up to 50 per project channel and 10,000 overall. None is removed
for its age before the hub's clock has run evenly for 15 minutes, so a machine that sleeps between two posts may keep a row on disk for
longer; a page never shows one older than 30 days. Settings belong to the
unscoped owner. The owner and scoped members with a current grant for the project can read the page. A member must opt in to scoped
shared boards to receive hints for those projects. The web and terminal clients read visible Review-enabled projects when they connect
and re-read after a hint (at most four pages). The rows appear in Team chat. On the board card the owner can select a channel from the
`#name`s the project's agents wrote to in its recent messages, with the saved choice always available. A refusal stops reads until the
next connection.

An agent's read (ADR-0130 Amendment C, t-6547): `BoardCall {tool: "project_notices", arguments_json: {"after"?, "limit"?}}`, with
`project_id` the calling agent's project and `from_run_id` its run, under the capability `board.project_notices.v1` (a node offers it
while its mesh may cross nodes; the hub agrees and answers it, `Hub::project_notices_call`). Answered (`BoardResult.shared` true,
`{"notices": [{"notice_id", "task_id", "accepted_ms", "channel"}], "more", "inactive_reason"?}`) only to a link that agreed it
(`protocol.capability_missing` otherwise), for a running agent of that node in that project whose run is `from_run_id`, on a node that
holds a folder of the project (`auth.forbidden`, `action` `project_notices`, otherwise); `after` is 1 to 64 printable characters and
`limit` 1 to 20 (10 when absent), anything else `protocol.invalid_message` (`field` `arguments_json`). It reads the store the page above
reads: the project's notices created in the last 7 days, oldest first, after the notice `after` names among them (from the oldest when it
names none of them), and `inactive_reason` as the settings read says it, or `no_channel`. A run's second read within a second is given
the first's answer again when it asks the same `after` and `limit`, else `mesh.rate_limited`, no parameter (memory only). Nothing is written.

Dispatcher notices (ADR-0130 Amendment B, built 2026-11-29): `TaskDispatch.dispatch_ref` (field 5) is the hub's
reference for a person's dispatch to a node that announced `task.dispatch_ref.v1`, and `BoardCall.dispatch_ref` (field 8) is the node
carrying it into the `task_claim` it makes for that dispatch, with `from_run_id` naming the run. The reference never goes into
`TaskDispatched`, the prompt, the agent or a log. `PersonalNoticesPage` (command 140; result 50 `PersonalNoticesPageResult`) reads the
signed-in person's own notices (`PersonalNotice`: project, task, report revision, accepted and created times, and `by_leader` (7,
t-6239): the leader the person granted gave the task with `task_give`, false for every notice written before; no reviewer), oldest first
after a cursor, at most 50 a page, a project the person can no longer read left out. `PersonalNoticesChanged {}` (event arm 101, hub only)
never goes into the log: the hub hands it to the recipient's own connections. The page also carries a flow's messages to the person
(`flow_messages` 3, ADR-0169 Amendment B; see "Flows").

Automatic pickup (ADR-0131 Amendment A): `TaskPickupSettingsSet` / `TaskPickupSettingsGet` (commands 137, 138; result 49
`TaskPickupSettings`) save and read the owner's pickup settings of a project (`enabled`, the allow-lists `node_ids` and `agent_kinds`:
at most 32 entries each, every entry 1 to 64 of `[A-Za-z0-9._-]`, else `protocol.invalid_message` naming the list); the read says
`active` and, when not, `inactive_reason` (`review_off`, `not_shared`). `TaskPickupEligibleSet` (139) marks an open task of a
Review-enabled board for pickup or clears the mark (`task.not_found` for a task the board does not hold or a board without Review,
`task.not_open` to mark a claimed or done task); the hub records `TaskPickupEligible` (event arm 99, hub only) when the mark changes, and
`TaskPickedUp` (arm 100, hub only) when a rule takes a task; `TaskSnapshot.pickup_eligible` (8) and `picked_up` (9) carry them, or they
follow the snapshot as review states do. The three commands are the unscoped owner's and the facts reach unscoped windows only.
`BoardCall.from_run_id` (6) and `request_seq` (7) and the capability `board.take_next.v1` belong to the `task_take_next` tool, which no
hub or node offers yet.

Published capabilities (ADR-0132): right after a link's `NodeLink { up }` the hub records `NodeCapabilitiesChanged { node_id, generation,
capabilities }` (event arm 97, producer `hub` only; a node that sends one is refused, field `node_capabilities_changed`): the
capabilities that link negotiated, of the hub's published list (agora-hub `PUBLISHED_CAPABILITIES`), sorted, at most 48 (32 until
t-6584 step 8; a window from before keeps the first 32 and the words it keeps wherever they stand, so on a machine offering all 33 it
loses `workspaces.v1`, the last in sort order); a window
keeps all of them. Each word a window checks on a machine is on that list, or one it reads only from the hub's Welcome
(`apps/web/src/net/publishedCapabilities.test.ts` reads both sides). A reader keeps it only
while that generation is the node's current link and the node is online; a newer `NodeLink { up }` or the current link's end makes it
unknown again, and a word about an older generation changes nothing. `NodeSnapshot.capabilities` (19) carries the current link's list:
present and empty means the link negotiated none of the published ones; absent means not known (offline, an older hub, or the word
not stored yet). It follows the snapshot's node visibility. A capability known present only means the hub can route that feature to
the node; the hub and the node still check every grant, policy and runtime condition.

Schema additions (ADR-0025/0026/0027, all new messages, nothing published changed): `agent.list` (`AgentList` -> `AgentListResult` of
`AgentSummary`; implemented on the node and as `agora agent list`), `EventAck` (hub -> producer, cumulative), `client.proto`
(`Subscribe`, `Snapshot` with `*Snapshot` tables mirroring the hub view, `PositionedEvent`; named `*Snapshot` because
`AgentState` is already the enum) and `enroll.proto` (`EnrollRequest`, `EnrollResponse`). Golden fixtures added for each.
Frame kinds on streams 0 and 2 are the ADR-0026 table.

Hub service (`agora-hub::server`, ADR-0011/0026/0027): one TLS port. A client certificate from the hub CA that is not revoked makes the
peer a **node** (named by the certificate): `Hello`/`Welcome`, `Resume`/`ResumeOk`, then `Event` frames; the hub answers with a cumulative
`EventAck` after each batch and when idle, and a `ResumeOk { from_seq }` on a gap. An event the hub cannot store (it holds another at
that number, the [event resend audit](../reviews/2026-12-04-event-resend-audit.md)'s S5) ends the link; to a node that offers
`events.refused.v1` the hub first sends `EventRefused { seq, error }` (stream 2, kind 17; code `hub.event_divergent`, param `seq`); it
never sends one to a node that did not offer that capability, which sees the link end as before. Nothing of that event is stored, and the
hub's log says `node link ended: <node> divergent event at <seq>`. The node shows it in `agora status` (link code `link.event_refused`,
the number as its parameter) and as the doctor's `hub-event-refused` warning, keeps the event in its buffer and its agents running, and
holds off before it dials again: 10 minutes, doubling with each refusal in a row up to an hour; a link the hub took and ended for another
reason starts it over, and so does a restart of the node (t-6238). The owner's way out, on that machine with its node stopped, is
`agora node reset-buffer` (t-10727): it sets the buffer aside (`events.refused.<secs>.log` with its ack, kept) and the next link numbers
on from the hub's next number with the node's announcement, as a fresh buffer does (`catch_up_with_hub`, ADR-0054, ADR-0055). A peer **without** a certificate is a client if its first
frame is `Subscribe` and its `Authorization: Bearer` token (or, for browsers that cannot set headers, the subprotocols `agora.v1, agora.bearer.<token>`; the hub echoes only `agora.v1`) is accepted (a `Welcome` naming the person's role (ADR-0106, section 1), then the `Snapshot` or backlog, then `PositionedEvent`s; too slow = dropped,
resubscribe with the last position), or an enrolling node if its first frame is an `EnrollRequest` command (one command, nothing else).
Enrollment answers are the same for a wrong, expired or used code (`auth.unauthenticated`), and guessing is locked out for everyone
(`auth.forbidden`). Frame kinds are in `agora_protocol::frame::kinds`.

Routed commands (ADR-0029, `agora-hub::router`): a signed-in client sends `CommandRequest` frames (stream 1, kind 0) with
`target_node` set. The hub answers `node.unknown` itself for a missing or never-seen node, a command it must not forward
(enrollment) is `protocol.invalid_message`, and a node that is not connected is `node.offline`. Otherwise it forwards the request
to that node's connection under a hub-chosen `request_id` (the idempotency key passes through) and maps the answer back to
the client's id; a node that disconnects first gives `node.offline`, no answer within 30 s `node.timeout`, and a client may
have 256 requests waiting. At most 1024 commands from all clients together wait to be written to one node connection
(`router::NODE_QUEUE_MAX`; the queue only grows while a write to that node waits); one more is `node.resource_limit`
`{resource: requests, limit: 1024}` and was never sent, so retrying it is safe. The node runs the command on its own control socket, so it gets the handler, policy and approval
rules of a local command (the hub cannot widen them).

Terminal relay (ADR-0029): a client sends `TerminalSubscribe` (with `target_node`) on a dynamic stream id it chooses (3+; any
other command on a dynamic stream, or a subscription on stream 1, is `protocol.invalid_message`; the hub refuses it, and the node
refuses it again on its hub connection, never relying on the hub, as it does a second subscription on a stream it still has
open, and judges an allowed one by the grants it applies on stream 1).
The hub reserves a dynamic
stream on the node's connection, forwards the request on it, answers on stream 1, and then copies the node's terminal frames
(kinds 0..=4 above; any kind is copied) to the client's stream without decoding or storing them. Input and resize are ordinary routed commands.
Kind 255 (`STREAM_CLOSE`, empty payload) ends a dynamic stream from either side: the client closing, the node leaving, or the
terminal exiting (after the exit frame) ends the relay. A node that stops and leaves a held terminal's process running in the holder
(ADR-0079) closes each stream of it, never sending an exit (t-12083), so the client subscribes again and gets the screen from the
next node. The hub queues a client's frames per stream and sends one frame of each
waiting stream in turn, so a quiet terminal's frame (a key's echo) never waits behind the backlog of others flooding beside it. A
client that falls 512 frames behind (over all its streams) is not waited for: the hub closes the relay of its stream with the most
frames waiting, on both sides, drops what waited for it, and the client resubscribes for a fresh snapshot (a hub-side
simplification of ADR-0029's "the node resends a snapshot"; the result for the client is the same and the node is never slowed). A
stream whose relay already ended (its exit queued) is never the one dropped; when only such frames fill the queue, the stream whose
frame arrives is the one closed, as before.

Window credits (ADR-0139): a window that sets `Subscribe.relay_credits` pays for relayed frames. The hub keeps at most 256 KiB of
relayed payload bytes (terminal and chat frames on dynamic streams; a close frame carries none) in flight to it that it has not
credited, and holds the rest in the fair per-stream queue above, where a window too far behind is let go as described. The window
sends `RelayCredit { bytes }` on control stream 0, frame kind 7, as it reads relayed frames, counting every relayed frame it receives
whether or not it still shows that stream. Credits beyond what was sent are ignored. A window without the field is not paced, and an
older hub ignores both the field and the frame, so a newer window sends credits to any hub. Output still queued for a stream whose relay ends (the node
closed it, its node left, the hub let it go) is dropped with the close, never sent after it: the window subscribes again for a
snapshot. The web window pays for a terminal's output once its terminal has taken it (and at the latest 500 ms after it arrived), and
for anything else when it arrives; the terminal client pays at 32 KiB, before its next wait for a frame. On the node, a thread bridges the
stream from the node's own control socket to the hub connection through a bounded queue.

Shared terminal size (ADR-0072, Accepted; `agora-hub::router`, no new message): several windows may watch one terminal, and it gets the smallest size
any of them asked for (tmux's "smallest"), so no window is clipped. The hub keeps, per `(node, terminal_id)`, the last
`TerminalResize` size of each client connection that has a relay for that terminal, and forwards to the node the smallest
`cols` and, separately, the smallest `rows` over those connections, only when that differs from the size the hub last sent or saw
in the terminal's own kind 2 frame (so a size set by a local client is noticed); otherwise it answers the request `ok` itself and
sends nothing. When a connection closes its terminal stream (kind 255 from the client) or goes away, its size no longer counts and
the others get the new smallest size (the terminal grows back); the last window leaving changes nothing. A refused subscription
counts as leaving. A relay the hub ends (slow client, node gone, exit) changes nothing by itself; the client's size counts again
when it resubscribes on the same connection. Rules: a connection that has not sent a size does not count (a viewer cannot, its
`terminal.resize` stops at the hub); a size of 0 is forwarded unchanged for the node to refuse as before; a dimension above the
node's limit (1000) asks for 1000. A `TerminalResize` from a connection that does not watch the terminal has no say while one
that does has a size there (answered `ok`, nothing sent), and is forwarded unchanged as before when none does (a script). The
hub-chosen size travels as an ordinary `TerminalResize` under a hub request id; nobody waits for its answer when the hub sends it
on its own. Within one connection the last size counts (two views of one terminal in one window share it). This is the one
command whose content the hub chooses (ADR-0072 amends ADR-0029 there, which otherwise forwards commands unchanged); it changes a
size, never what the policy allows. Clients on the node's own control socket (the terminal client, `agora` commands on that machine) talk to the node
directly: there the last resize still wins, and the hub's windows see that size in the terminal's resize frame. Clients report the
size that fits their view and show the terminal at the size of the node's resize frame, never reporting that size back (the web
window: `apps/web/src/terminal/sizing.ts`; it says its size again right after every subscription).

Client sign-in (`agora-hub::signin`): `agora hub login` (and `agora hub run`, once at start) prints a one-time code (`XXXX-XXXX`, about 39
bits, 10 minutes, single use). The web app trades it with `POST /api/session` (`{"code": "..."}` → `{"token": "..."}`, 401 for a
wrong, expired or used code, 429 once an address or the whole hub is locked out: `agora-hub::password::Guard`, five free misses an
address, then a lockout doubling from a minute up to an hour, and fifty for the hub) for a session token: 128 random bits, stored only as
a hash, valid 30 days and extended to a full term on use once less than half is left (`SESSION_TTL_MS`); signing out, "sign out
everywhere", a password change (every other session) or ending it from the list of where the person is signed in ends it at once,
and a live connection on it within a second. The token is the bearer credential above (a browser sends it as the WebSocket subprotocol
`agora.bearer.<token>`, which the hub never echoes). `<hub dir>/token` stays valid for scripts: it is not a session, so none of those
ends it. `agora hub token rotate` replaces that token (K15): the hub reads the file again when it changes, so a window or script that
used the old one is ended at its next check, within a minute. Previously paired machines keep their certificates, and device
endorsements remain valid. `agora hub machines` lists known machines. `agora hub machines forget NAME --refuse-return` removes an
offline machine and revokes its certificates. From a trusted browser, use Settings → Your other devices to remove an endorsed
browser (`DeviceRevoke`).

Metrics token (ADR-0076, `agora-hub::metrics_token`; no protocol message, the hub's HTTP surface only): `GET` or `HEAD /api/metrics`
(only with `agora hub run --metrics`, else answered as an unknown path) accepts `Authorization: Bearer agm_<64 hex digits>` besides the
owner's session. That token is made with `agora hub metrics-token create NAME [--expires DAYS]`, kept only as a SHA-256 hash in the
`metrics_tokens` table, looked up on every request, and accepted nowhere else: any other path and the WebSocket treat it as an unknown
token (401). A bearer that is neither a live metrics token nor the owner's session is 401, counts toward the address's sign-in
lockout, and is 429 while locked out; a member's or viewer's session is 403.

Screen password (ADR-0067, `agora-hub::password`; additive JSON on the same HTTP routes, no protocol message): `GET /api/session` →
`{"passwordRequired": bool, "passwordSet": bool}` (required only when one is set and the TCP peer is not loopback). `POST /api/session`
also takes `"password"`; without the right one from a non-loopback peer it is 401 like a bad code (the code is not spent). Wrong codes,
passwords and passkeys are limited per address (5 tries, then 1 minute doubling to 1 hour; loopback at most 1 minute) and codes and
passwords also hub-wide (50), 429 while locked out; every 401/429 is answered after 250 ms. A 429 to `POST /api/session` carries
`Retry-After: <seconds>`, the time left of the lockout rounded up (t-6158). A WebSocket upgrade is limited too (ADR-0067 rung 5, t-6753): per address (30 at once, then one every 2 seconds) and for the hub (300 at once, then ten a second); past either it is answered `429` with `Retry-After` and `{"error":"ws.rate_limited"}` before anything is read of it, and the hub's own machine is never limited. The terminal client does as the window: with `--code` from
another machine it reads `passwordRequired` first, and when it is true it asks for the password (echo off, from a terminal only;
without one nothing is sent) and sends it with the code. `DELETE /api/session` with a bearer ends that
session ("Lock"). `POST /api/password` (`{"password", "current"?}`, owner session; `current` needed when one is set) sets it and ends
every other session (400 `{"code":"password.too_short"|"password.too_long"}`, 401 wrong current, 403 not the owner).
From a non-loopback peer with a password set, `POST /api/passkey/register-begin` and `register-finish` also need `"password"` (401
without it, counted like a sign-in); changing or clearing the password deletes passkeys added from elsewhere without it (their ids are
not in the setting `passkeys_vouched`; a passkey added from elsewhere without it under the id of a removed passkey first takes that
id off the list). Passkey `login-finish` counts only toward the per-address limit. The idle lock of a window
uses `DELETE /api/session`. The hash is a setting (`screen_password`: `pbkdf2-sha256$<rounds>$<salt hex>$<hash hex>`), not a schema change.
Remote password work shares two blocking-work slots per hub. Code sign-in and passkey registration need a slot when they
have a screen password to verify. Password settings and passkey registration validate their session first. Password settings
for the owner on loopback use a reserved slot. A request that requires a busy slot gets HTTP 503 with an empty body before it
counts as an authentication attempt.

Where you're signed in (ADR-0067 rung 5, additive JSON, no protocol message): `GET /api/sessions` with a bearer →
`{"sessions":[{"id","createdMs","expiresMs","origin","current"}], "publicNames"?: [..]}`, the live sessions of the same person as the
bearer only (the same `user_id`; the owner's sessions name none), newest first; 401 without a live session. `id` is 32 hex characters:
128 bits of SHA-256 over `agora-session-handle-v1\0` and the token's hash, so it is neither the token nor the key previews name a
session by. `origin` is how and from where the session signed in (`<code|passkey> <address> <browser>/<system>`, at most 256 bytes;
`""` for a session made before hub store schema 25; the migration takes the write lock before it looks, so two processes opening the database at once add the column once).
The terminal client uses `terminal/macos`, `terminal/windows`, `terminal/linux` or `terminal/other` as a display hint only.
`publicNames` is there only while a public proxy name is on (rung 4,
`agora remote proxy`) and only in this answer to a session, never before sign-in. `DELETE /api/sessions/<id>` ends one of the bearer's
own sessions (200 `{}`); an id that names none of theirs, another person's included, is 404, a malformed one too; the ended session's
WebSocket closes at its next check (10 s) and its previews at once; audit action `session_end` with the ended session's short id.
How this hub can be reached (ADR-0067 Amendment A, A2; additive JSON, no protocol message): `GET /api/reach` with an owner session's bearer →
`{"passwordSet","listen":{"addr","beyondLoopback","lan","tailnet","public"}|null,"tailscale":{"state":"ok|not_installed|logged_out|no_name|error","name"},
"serve":{"name","port"}|null,"foreignServe","funnel","proxy":{"state":"off|on|damaged","hosts","header"},"names","publicUrlHost","fromWindow","proxyFromWindow"}`, fixed words and
host names the machine checked (`fromWindow`, ADR-0067 Amendment A3: whether the node on the hub's own machine is connected and offers `remote.access.v1`, so the window may show the button; read at each answer, not taken from the reused text; `proxyFromWindow`, ADR-0067 Amendment B, the same for `remote.proxy.v1` alone, never inferred from `fromWindow`); 401 without a live session and 403 for a member or viewer, both with an empty body, decided before anything
is computed; 404 on a hub started without the binary's probes. The answer is computed off the async threads, one at a time, and reused for
10 s. Read only; `Cache-Control: private, no-store`. Both answers, `GET /api/audit`'s,
and every answer to a `POST` of these routes (`/api/session`'s token, `/api/password`, `/api/passkey/*`, `/api/preview/enter`'s ticket)
carry `Cache-Control: private, no-store`; a file of the web app under `/assets/` (named by its content's hash)
`public, max-age=31536000, immutable`; every other answer `no-cache`. A web app file the binary stores deflated goes out
`Content-Encoding: gzip` to a request whose `Accept-Encoding` names gzip with a weight above zero, and every web app file but
its HTML pages names `Vary: Accept-Encoding` (t-6524).

Passkeys (`agora-hub::passkey`, WebAuthn, ES256 only, no attestation): a signed-in session adds one with
`POST /api/passkey/register-begin` (`{}` → `{"challenge","rpId"}`, `Authorization: Bearer <session>`) and `register-finish`
(`{"id","publicKey"(SPKI),"clientDataJSON"}`, all base64url). Without a session: `login-begin` (→ `{"challenge","rpId","ids"}`) and
`login-finish` (`{"id","authenticatorData","clientDataJSON","signature"}` → `{"token"}`, 401 on any failed proof, 429 while locked
out). The relying party id is the request's `Host` without the port and the origin must be that host; challenges are single use and
last 5 minutes, at most 4 waiting per address (an IPv6 address by its /64; a fifth drops that address's oldest) and 256 hub-wide (when
full, the address holding the most loses its oldest); user presence and verification are required; a signature counter that counts must rise. The hub stores public keys only
(schema v4, table `passkeys`, at most 32).

Mesh posts between nodes (ADR-0031): a node sends `CommandRequest{mesh_post{to: "<node>/<agent>", body, from_agent}}` on stream 1
(kind 0) and the hub answers on the same stream (kind 1) with the node's request id. This is the only command the hub accepts from a
node. The hub forwards it to the target node as an ordinary routed command with `to` rewritten to the local agent id and `origin`
set to the sending node's id (the connection's certificate), overwriting anything the node wrote; at most 64 per node are waiting at
once. Errors: `node.unknown`, `node.offline`, `node.timeout`, `node.resource_limit`, `protocol.invalid_message`, and the target
broker's `mesh.*` codes.

`usage.report` (ADR-0033): a client command the hub answers itself (no `target_node`; one that names a node is refused). It returns
`UsageReportResult`: per agent (`<node>/<agent>`) the model, tokens and an optional `micro_usd` estimate (absent when no price is known),
the sum, and when the prices were refreshed (0 = the table bundled with the release).

Initial event families:

| Family | Examples |
| --- | --- |
| node | `NodeOnline`, `NodeOffline`, `NodeResources`, `NodeLink` (hub-written presence, ADR-0070) |
| project | `CheckoutDiscovered`, `WorktreeCreated`, `WorktreeRemoved`, `GitStatusChanged` (the node checks each running agent's workspace every 5 s and reports when the changed-file count, line counts or HEAD differ from the last report; t-5165: a workspace whose check runs past 10 s keeps its last counts and is checked again after 12 rounds, so its counts can be up to about 70 s old; t-14105: a workspace that read the same three times in a row while none of its agents worked, drew or was typed to is checked every 15 s until something moves, an agent starts, or a client asks for its diff or its `git.status`, which keeps it at 5 s for 30 minutes; a web view of the changes that stays open sends `git.status` every 25 minutes while its page is shown, and once more a minute after one that failed) |
| agent | `AgentStarted`, `AgentStateChanged`, `AgentSessionReported`, `AgentUsageReported`, `AgentQuotaObserved` (ADR-0091), `AgentAlwaysAllowed` (ADR-0101), `AgentUnreadChanged` (ADR-0147 Amendment A), `AgentExited` |
| terminal | `TerminalOpened`, `TerminalTitleChanged`, `TerminalClosed` |
| approval | `ApprovalRequested`, `ApprovalResolved`, `AgentStartRefused` (ADR-0057) |
| mesh | `MessagePosted`, `TaskChanged`, `LeaseGranted`, `LeaseReleased`, `HandoffCreated` |
| files | `FilesChanged` (batched paths; no node sends it: clients read files again when `GitStatusChanged`, `WorkspaceStatusChanged` or `AgentStateChanged` arrives) |

## 4. Commands (client → hub → node)

Request/response with `request_id` and `idempotency_key`. Responses are `Ok { result }` or
`Err { code, params }` (see `error-codes.md`).

Team audit (ADR-0049) includes `project_id` and `agent_id` when the command or the hub's node-qualified view
identifies those targets. For a hub-side `AgentForget`, the audit row takes the node and local agent id from the
qualified key and resolves the project before forgetting. `TerminalOpen`, `GrantRevoke` and `PreviewOpen` record only
node attribution. `TaskUpdate` and `TaskDispatch` record the `project_id` sent in the request when supplied. Signed
commands record `requested_device_id` from the request. A fresh, successful node reply establishes `signer_device_id`. Replies to requests with a caller-supplied idempotency key may be cached, so
such replies leave the signer field empty. A `preview.enter` row (ADR-0088) records `forward_id` and, when the entry is let in,
`port`. Earlier rows and commands without the corresponding identifier use empty strings.

Initial command set: `project.list`, `agent.start`, `agent.stop`, `agent.prompt`, `agent.set_mode`,
`terminal.open`, `terminal.input`, `terminal.resize`, `terminal.subscribe`, `files.list`, `files.read`,
`files.write`, `files.watch`, `git.diff`, `git.status`, `worktree.create`, `worktree.remove`,
`approval.resolve` (signed, ADR-0020), `mesh.post`, `task.update`, `node.policy.get`.

Implemented by the node today: `project.list`, `agent.*`, `terminal.*`, `approval.resolve`, `mesh.post`, `agent.list`, `agent.kinds`,
`chat.subscribe` (ADR-0038: a conversation stream, below), `git.status`, `git.log` (ADR-0037: newest first, default 30, at most 200), `git.diff`, `files.list` and `files.read`. The git and files commands answer only for the workspace of one of the node's own agents (`worktree_id` is the id
the node reported in `WorktreeCreated`); a path that is absolute, climbs with `..` or starts with `:` or `-` is refused as
`protocol.invalid_message`. `git.diff` is the unified diff against HEAD plus the new files git does not track yet (shown as
all-added, at most 50 files of at most 64 KiB; one asked for by its path, up to 512 KiB), and an answer is cut at 512 KiB. Its form does
not follow the git settings of the person or the repository (`a/` and `b/` before the names, renames found, no copies). In a repository with no commit yet there is no HEAD:
`git.diff` and the counts of `git.status` compare with git's empty tree, so every file is new, and `head_commit` is empty (#941). It covers the workspace folder only and names
every file from that folder, so each name is a path `git.diff` and `files.read` take: for a workspace that is the folder `web/`
of a repository, `web/a.txt` is `a.txt`; a rename across the folder's edge shows as the file added or deleted inside it. At a
repository's root the names are the repository's own. Beside the text (ADR-0071; added fields, old clients ignore them, so no
capability), `GitDiffResult.paths` (3, `ChangedPath { path, status, old_path, binary, added?, removed? }`, names as bytes) names every changed file of the
same scope, the text's or not: what git's raw output says for tracked files (renames found, so `old_path` is set for `RENAMED` and
`COPIED`; `binary` from `--numstat`), then each untracked file as `ADDED` (`binary` when its first 8,000 bytes hold a NUL; at most 500 are opened, never through a link
and never waiting on a FIFO, the rest count as text; a secret file's bytes give only that one bit and are never sent). At most
5,000. Optional `added` (5) and `removed` (6) carry numeric numstat counts, including zero. Binary and unavailable counts are absent.
A changed tracked file that the node
cannot open (no permission, held by a program) is left out of the text and named as `MODIFIED` without counts, at most 100 of them; the
other files are answered as usual (t-13509). `paths_truncated` (4) says more were left out. `diff_truncated` (5) says the text was cut at 512 KiB. The node gives the
text and the names 24 s together from receipt on the node's control connection, under the uplink's 25 s wait and the hub's 30 s wait (t-5149): git is stopped then, and what it had not written is answered as
cut, with the same two fields (a changed tracked file of some GiB keeps git hashing it that long). An older node sends
neither: no names, and a cut judged from the text's length. If the optional list of names fails, the text can still be returned without the list.
An exception is a failure to prepare the private Git index or a resource limit during that read. The node reports a failed
read so the window can offer a retry. It keeps Git's index refresh and lock in its own data folder for each diff,
including the counts in `git.status`. A symbolic link in place of the index is refused.
See [the index lock checks](../reviews/2026-12-24-git-index-lock.md).
`git.status` has the same 24 s (t-5165). Its counts hash every changed tracked file, so when the time runs out it answers
`node.timeout` (`node_id`), never counts git had not finished. A history read (`git.log`, including one starting at a given commit) has its own
9 s (the terminal waits 10 s) and answers the same error on expiry. Folder checks count against these budgets, as do Git calls to check submodules, read filter settings
and choose a base for a branch without a commit. If the final submodule check cannot finish in time, no unchecked
text or paths are returned and the corresponding result is marked cut. The node lists new files before hashing
tracked changes, once for both the text and the names. Both parts still report tracked files first. If hashing
uses the remaining time, the verified new files can still be shown. The tracked text read leaves up to one second
of its budget for the final submodule check in case the index changed.
`files.list` hides `.git`, and refuses a folder with more than 209,715 entries (`node.resource_limit`, `resource = response`, as an answer above the 1 MiB frame is: none that big could fit) without reading the rest; `files.read` refuses
files above 512 KiB (`files.too_large`) and paths that leave the workspace, symlinks included, and links that never resolve (a missing target, a link to itself, a ring of links) (`files.outside_root`), checked again on the opened file so a link swapped in after the check is still refused.

UTF-16 text (#940). A file that is UTF-16 with a byte-order mark (`FF FE` or `FE FF`; Windows PowerShell 5.1's `>` writes the
former), of even length, valid UTF-16 and with no control character other than a tab, a line break, a carriage return or a form
feed, is text. `files.read` still answers its bytes as they are (a download is the file itself); clients decode it for showing.
Where git prints `Binary files ... differ` for such a file (it holds NUL bytes, and the node runs git with `--no-textconv`), or
prints its raw bytes as text (a file with no zero byte: one line of characters above U+00FF), the `git.diff` section is written
by the node as git writes a text diff (three lines of context), from the decoded text of both sides (HEAD's and the workspace's,
each at most 64 KiB, at most 50 such files); a new file that git does not track is shown decoded the same way. The `diff --git`,
mode and `index` lines are git's, so the blob ids are those of the bytes. A section stays git's when a side is not text, cannot be
read, or the two texts are the same (only the encoding changed). A secret file is still cut to its name, and the workspace's file
is read with the secret check of `files.read` (on where the opened file really is) unless `files.show_secret` is on. Nothing is
ever written back in another encoding.

Secret files (ADR-0080). The node decides by file name (case-insensitive, any folder): `.env` and `.env.*` (not `.env.example`, `.env.sample`, `.env.template`), `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.kdbx`, `id_rsa`, `id_dsa`, `id_ecdsa`, `id_ed25519` (not their `.pub`), `.npmrc`, `.pypirc`, `.netrc`, `.git-credentials`, anything inside a folder named `.ssh`, `.aws` or `.gnupg`, and `.docker/config.json`. Added to the schema (old clients ignore them, so no capability): `FileEntry.secret` (4), which `files.list` sets on such entries (it still lists them); the error `files.secret` (`path`), which `files.read` answers for the requested path or for where a link leads; `GitDiffResult.secret_files` (2, `SecretFileChange { path, added, removed }`) and, in `diff`, a changed secret file as its `diff --git` line plus mode and rename lines, with no hunk, blob id or content. The change counts of `git.status` are unchanged. The owner's policy line `files.show_secret = true` (any other value is off; the hub cannot change it) turns all of this off for the machine; `agora doctor` says when it is on.

### Selected directories (ADR-0052)

Capability `workspace.directory` adds commands without changing `AgentStart`: its empty `worktree_id` still means
create a worktree. New clients refuse an unavailable directory launch rather than falling back to isolation.

| New command / request oneof tag | Fields and result |
| --- | --- |
| `directory.inspect` / `DirectoryInspect` (81) | `path`, `create_project_id`, `authorization` → `DirectoryInfo` (Ok tag 18): canonical `path`, `project_id`, `git_root`, `branch`, `portable`, `previous_project_id` |
| `directory.list` / `DirectoryList` (84) | `path` (empty: the user's home folder), `authorization` → `DirectoryEntries` (Ok tag 21): canonical `path`, `parent` (empty at a root), `entries[]` of `{name, is_git}`, `truncated`. Folders only, sorted by name, at most 500 per answer; folders ADR-0052 refuses to launch in are not listed; capability `directory.list` (ADR-0053) |
| `workspaces.list` / `WorkspacesList` (141) | `authorization` → `WorkspacesListResult` (Ok tag 51): `workspaces[]` of `{path, branch, state, reason, free_since_ms, until_ms, size_bytes, size_truncated, build_output_bytes, needed[]}`, `truncated`. Only the worktrees the node made for agents; capability `workspaces.v1` (ADR-0064, "Workspace clean-up" below) |
| `workspaces.clean` / `WorkspacesClean` (142) | `paths[]` (empty: every `cleanable` one), `build_output_only`, `dry_run`, `authorization` → `WorkspacesCleanResult` (Ok tag 52): `outcomes[]` of `{path, action, state, reason, removed[], freed_bytes, needed[]}`; capability `workspaces.v1` (with `workspaces.selected.v1`, `build_output_only` also takes a selected folder an agent of the node works in, ADR-0064 Amendment B) |
| `agent.forget` / `AgentForget` (85) | `agent_id`; answered by the hub, which appends `AgentForgotten` (event 36, `agent_id` is the hub-wide key `<node>/<id>`) and stops listing the agent; `agent.running` while it runs; the earlier events stay in the store (ADR-0053). ADR-0108: the hub then passes it on, as `AgentForget` with the node's own id (`agent-7`), to a node that offers the capability `agent.forget.local` (never to one that does not): at once when the node is connected, otherwise after its next `Welcome`. It keeps the forgets each node owes in its settings (`forget.<node>`, at most 1000 per node, oldest dropped first; a hub restart keeps them, forgetting the machine drops them). It drops one when the node answers with a decision (`ok`, `agent.running`, `protocol.invalid_message`, `approval.grant_required`, `node.policy_denied`, or any other code but the next three). ADR-0108 amendment A: an answer `node.offline` (a stopping node), `node.timeout` or `internal` keeps it, to be sent again after the node's next `Welcome`, and after `node.offline` the rest wait for that connection too; at its 5th such answer it is dropped (the count is kept in `forget.<node>` too). A connection lost before an answer keeps it, uncounted. The node refuses `protocol.invalid_message` (`field: agent_id`) for an id that is not a plain name (letters, digits, `-`, `_`), and `agent.running` while the agent runs there (also in the holder, waiting for a restart, or being resumed), touching nothing; otherwise it removes `<id>.jsonl` and `<id>.earlier.jsonl` through its transcript writer, empties the agent's ring and no longer offers it for Resume, and answers `ok` (also for an agent it does not know). Not signed; it passes the node's grant gate (ADR-0041) like any routed command. A client's `AgentForget` with a `target_node` is still refused |
| `node.forget` / `NodeForget` (93) | `node_id`, `refuse_return`; answered by the hub, owner only (`auth.forbidden` otherwise), with no `target_node` (`protocol.invalid_message` otherwise). `node.online` while the machine is connected, `node.unknown` for one the hub never saw. With `refuse_return` every certificate enrolled under `node_id` is revoked first. The hub appends `NodeForgotten` (event 15, producer `hub`): its snapshot leaves out that machine and everything keyed under it (folders, worktrees, terminals, approvals, agents); a later `NodeLink { up }` (or `NodeOnline`) of the same node lists it again with the agents it still runs, and the ones closed before stay forgotten. A client that joined while the machine was hidden holds none of its records and no event repeats them, so when it comes back the hub lets every live client go, and a client resuming from a position before that return gets a snapshot instead of a replay (`View::remembered_at`, rebuilt at start). History and usage stay (ADR-0073). The web window is served by its hub, so it always matches it; there is no separate client capability |
| `known_folder.forget` / `KnownFolderForget` (223) | ADR-0157 Amendment B: `node_id`, `path` (exactly as the machine spelled it in `CheckoutDiscovered` or `WorkspaceRegistered`); answered by the hub, never forwarded, with no `target_node` (`protocol.invalid_message` otherwise). The hub answers the owner with an empty `CommandOk` and appends `KnownFolderForgotten` (event 136, producer `hub` only: a node's is refused), after which its snapshot leaves out that machine's checkouts and workspaces at that path until the machine announces the folder again; anyone else gets `auth.forbidden`, a path the hub does not list for that machine `protocol.invalid_message` with `field=path`, and a folder a running agent works in the same with `reason=in_use`. The audit row names the machine only (`known_folder.forget`). A scoped window never gets the event. No device signature: it changes only the hub's record |
| `agent.launch` / `AgentLaunch` (82) | canonical `path`, expected `project_id`, `kind`, `separate_worktree`, `authorization`, `accept_identity_change` → `AgentLaunchResult` (Ok tag 19): `agent_id`, `terminal_id`, `workspace_id`, actual cwd `path` |
| `workspace.query` / `WorkspaceQuery` (83) | `workspace_id`, `operation` (`list`, `read`, `status`, `diff`, `history`), relative `path`, `limit` → existing file/Git results |

A start of a kind whose program the machine cannot find (`AgentStart`, `AgentLaunch`, `AgentResume`, and the mesh `agent_start`) is
refused with `agent.program_missing` (`kind`, `program`; #903): the program the node looks for (the adapter command, the ACP command
or the launch command) is not installed by `agora agent install`, not on the node's `PATH`, and not an existing path, the same check that
marks the kind `installed: false` in `AgentKinds`. Older nodes answered `internal`.

The node canonicalizes and re-inspects before launch; a path or project ID mismatch is refused. It persists confirmed
path/identity associations; changed metadata requires `accept_identity_change`. Metadata creation is explicit, uses
create-new semantics and never commits or overwrites `.agent-project.json`; the file is written whole beside it
(`.agent-project.json.<32 hex>.tmp`) and moved into place by a rename that never replaces, so it is never seen, or left by a killed
node, empty, and never has two names (#1150). Where that rename is unsupported it is hard-linked into place, and where links are
unsupported or not allowed it is created in place; a leftover of that form, a regular file at least a minute old, is removed by the
next inspection. The metadata contains `{"project_id":"UUID"}`;
portable domain IDs use `id:<uuid>`. Without metadata, Git discovery remains unchanged; standalone folders use
`folder:<node>:<canonical path>` without a fabricated root commit. A folder whose canonical path is not valid UTF-8 is
refused (`directory.path`): the path travels as text, and a lossy spelling would name another folder. Metadata must be a
normal file, at most 4096 bytes, with a valid UUID, checked again on the open file before it is read (a link swapped in after
the check is refused). An owner confirms its association; metadata is not an access grant.

A Git project's id is `<host>/<path>#<root commit>` (`#<root commit>` without a remote): the `origin` URL without scheme, user,
port, trailing `.git` and slashes, the host lowercased, the root commit in lowercase hex. ADR-0115: on the hosts `github.com`,
`gitlab.com`, `bitbucket.org` and `codeberg.org` (exactly; not their subdomains) the path is lowercased as well, so
`https://github.com/Owner/Repo` and `git@github.com:owner/repo.git` give one id; on every other host the path keeps its case.
An older node still sends such an id in its remote's case. The hub reads it folded wherever it reads a `project_id` from an
event (`CheckoutDiscovered`, `WorkspaceRegistered`, `AgentStarted`, `AgentInterrupted`, `TaskChanged`, `TaskDispatched`: its view,
snapshots, board membership, the events it sends a window) or a `BoardCall`; stored events are not rewritten. It remembers the
spelling each node last reported for a project (its `CheckoutDiscovered`/`WorkspaceRegistered`) and puts a project id it sends that
node (`AgentStart`, `TaskUpdate`, `TaskDispatch`, `BoardJoin`, and `DeliverTaskHandoff` when the hub sends one) in that spelling; a signed `AgentLaunch` is
never changed. Every board an older hub stored under another spelling is merged into the folded project's board once (a task id
taken twice gets a new one) and stored under the folded id. One the hub could not restore on its own is left out of the merge and
kept as stored (F2420), so the folded board stays usable. A member's grant is stored folded, read folded, and revoked in every
spelling. A node compares a confirmed
folder binding, a resumed agent's recorded project, a signed launch's project and a device's `device.<id>.projects` with the
folder's id after folding both, so an id that differs only by this fold is the same project (no `directory.identity_changed`,
no `agent.folder_changed`); a new launch still needs `accept_identity_change` for any other change. A continuation can keep its recorded project under ADR-0209.
ADR-0189: the same fold names a repository in the table of known moves (`agora_core::KNOWN_MOVES`, compiled in) where it lives
now: `github.com/ersinkoc/agora#<root>` is read as `github.com/agorawing/agora#<root>` everywhere the case fold applies, and a
statement the owner signed under the former id (a team grant, a flow, a start grant, a shared item's scope, a GitHub action) is
the project's, its signature checked over the bytes as signed. No message changes shape. The table names projects, never
addresses: what talks to GitHub (a machine's `gh` read of its `origin`) asks for the repository where the remote points
(`agora_core::normalize_remote_address`, t-10616).

`WorkspaceRegistered` (event tag 24: `workspace_id`, `node_id`, `project_id`, `path`, `git_root`, `branch`,
`managed_worktree`, `files_changed`) and `AgentWorkspaceBound` (35: `agent_id`, `workspace_id`) precede `AgentStarted`.
That `AgentStarted` leaves legacy `worktree_id` empty. `WorkspaceStatusChanged` (25) carries changed-file/line counts
and HEAD for the workspace. Each agent started in a folder registers it again, also a folder other agents share; such a
registration leaves `files_changed` at 0, and the node sends the folder's `WorkspaceStatusChanged` after it, even when the
counts did not change, so the latest counts follow it (#1017). A registration the node restates (a resync) carries the
counts it last sent. The counts (here, in `GitStatusChanged`, `git.status` and the mesh's `files_changed`) cover the
workspace folder only, the same scope as `git.diff`, and `files_changed` is the number of files that diff has: for a folder inside a repository, changes elsewhere in the repository
are not counted, and a rename across the folder's edge counts as the file added or removed inside it. Node workspace IDs are `directory:<canonical cwd>`; the hub qualifies IDs with the
producer node and does not trust a supplied `node_id`. `Snapshot.workspaces` (10) and `agent_workspaces` (11) retain
these associations through replay/reload. Published worktree messages/fixtures remain unchanged.

Inspection and launch over the hub always need `DirectoryAuthorization`: trusted `device_id`, random 128-bit hex
`nonce`, `expires_at_ms`, ECDSA P-256/SHA-256 `signature` in IEEE P1363 format. The signed UTF-8 fields are NUL-separated,
with no trailing NUL:

```
directory-action-v1\0node\0operation\0path\0kind\0project_id\0option\0identity_change\0nonce\0expires_at_ms
```

Here `operation` is `inspect` or `launch`; inspect leaves kind/project empty; `option` is `1`/`0` for metadata creation
or separate-worktree launch respectively. `identity_change` is `0` for inspect and the confirmation flag for launch.
No field may contain NUL. Expiry must be in the next five minutes (browser signs for two). Used device/nonce pairs
are persisted until expiry, surviving a node restart; the bounded cache fails closed on corruption or exhaustion.
Generic start grants cannot authorize a substituted directory. A device the node limits to some projects (ADR-0049:
`device.<id>.projects`, or inherited through an endorsement) may sign these operations (and `list`, `resume`) only inside
those projects, judged after its signature by the node's own records, never by what the request or the folder claims: the
canonical folder must be one the node already knows for a project, or lie inside one (the nearest known folder decides;
known folders are the owner-confirmed launch bindings and the checkouts registered with `node run`; a registered project's
id or name for `inspect`, an id before a name and a name two projects share for none); that project must be one of the device's, and for `launch` also the signed `project_id` (the
launch then checks the folder's identity against it as for every launch). `resume` uses the project the node's session
ledger holds for the agent. Refused with `auth.forbidden` (`action: directory`): a folder the node knows for no project or
for another one (also its parent folders, `..`, the home folder), `inspect` with `create_project_id`, `launch` with
`identity_change`, an agent the ledger does not place, and any directory action when the node cannot place folders.
Unlimited devices are unchanged. The local owner-only control
socket has no extra signature requirement. Workspace diffs are rooted at the selected directory, including an empty requested path; they do not include parent-checkout changes.
Workspace queries inherit the existing file/Git path, symlink, `.git` and
size guards and require a workspace used by a managed session. Hub members/viewers can query only granted workspaces.

### Workspace clean-up (ADR-0064 decision 3)

The window's "Clean up workspaces", "Remove workspace" and "Clean build output" ask the node through two commands, offered by a node
with the capability `workspaces.v1` (the hub refuses them for any other node, `protocol.capability_missing {capability:
workspaces.v1}`). They act only on the worktrees the node recorded making for agents (`agora workspaces` lists the same), never on
a folder it did not make. The words in `state`, `reason` and `action` are the ones `agora workspaces` prints; clients word them.
A folder of an agent that the system does not answer for within 2 s (a network drive that is gone) could really lie in any of them:
every one is `in-use` until it answers, and none is removed. One whose own repository lies there is `left-behind` with `git-failed`,
its size as last measured and its build output 0; a clean-up asks anew and keeps it as long as there is no answer.

- **`WorkspacesList`** is signed over `directory-action-v1` with the operation `workspaces`, an empty path, kind and project, and
  both flags `0`: `directory-action-v1\0node\0workspaces\0\0\0\00\00\0nonce\0expires_at_ms`.
- **`WorkspacesClean`** is signed over its own domain, so a hub can neither add, drop nor reorder a path nor change a flag. `paths`
  is a length-prefixed list (`<count>` then `:<byte length>:<path>` per path, in the order sent; `[]` is `0`), and each flag is
  `1` or `0`:

  ```
  workspaces-clean-v1\0node\0paths\0build_output_only\0dry_run\0nonce\0expires_at_ms
  ```

  At most 500 paths, each at most 4096 bytes, or the signature is refused. Shared vectors checked by the node, the terminal client and
  the web window: `schema/fixtures/signing/workspaces-clean-v1.json`.
- **Both are the whole machine's**: a device the node limits to some projects (`device.<id>.projects`) is refused (`auth.forbidden`,
  `action: workspaces`), and in team mode the hub refuses them to a member or viewer (`auth.forbidden`), as `NodePolicyGet`. Nonces,
  expiry and replay are as for the directory actions above. On the node's own control socket (the owner) no signature is needed.
- **The node never forces.** A clean removes what nothing would be lost with (`cleanable`, or `waiting` when the person asks: the
  grace period is the node's own pass, not a person's), and keeps everything else as `kept` with its state and reason; it never
  removes a workspace in use. `build_output_only` removes the build output of the named workspaces and keeps them, also those that hold
  work (decision 4). A path the node did not record is refused before anything is removed (`workspace.unknown {path}`). Removing a
  workspace that holds work, with a confirmation that names the loss, is not part of `workspaces.v1` (dropped, ADR-0064 Amendment B).
- **A selected folder's build output** (ADR-0064 Amendment B, capability `workspaces.selected.v1`, no new message). With
  `build_output_only`, a node that offers it also takes a path it did not record when that path is a folder an agent of the node works
  or worked in as a selected folder (a directory agent in its session ledger, not a separate worktree it made), or that folder's Git
  top; it is never taken only because it is named, nor in the node's worktree folder. Its outcome's `path` is the Git top, whose build
  output goes by the worktree rule (`target` beside a `Cargo.toml`, `node_modules` beside a `package.json`, the owner's
  `workspaces.build_output`; each a real folder at the top that git ignores and that holds nothing tracked): `would-remove` or
  `build-output-removed` with `removed[]` (empty when there is none) and `freed_bytes`, or `kept` with state `in-use` while an agent
  runs at or below it. Without `build_output_only` such a path is `workspace.unknown`, as is any other path, all checked before
  anything is touched; a selected folder is never removed or listed. A window offers it only where the node publishes the word.

### Node-local control socket

A node serves the same commands on a local socket (owner-only; `agora node run`, default `$AGORA_HOME/node.sock`)
so it can be driven with no hub. Local commands and replies are protobuf payloads in the binary frame envelope above.
`CommandRequest` goes on stream 1 with kind 0 and
`CommandResponse` comes back on stream 1 with kind 1, matched by `request_id`; a retry with the same
`idempotency_key` gets the stored response (addressed to the retry) and repeats nothing. The responses are kept in memory, the last 256.
A message to an agent (`AgentPrompt`) with a key is known over a restart of the node too: before it is typed, a hash of its key, agent, text
and images is written to `<data>/message-keys.log` (never the text), and its outcome after it. It is not synced: it holds over a restart
of Agora, not over a crash of the computer, which ends the agents as well. Sent again, one that was
accepted in the last 24 hours is answered `Ok` and not typed; one whose outcome was not kept (the node stopped while it took it, it was
queued behind a turn, typed but not entered, or the agent's adapter gave no answer) is refused with `node.timeout` for ten minutes, as nobody can say whether it arrived. A
disk that takes no line stops no message.
A new task (`BoardEdit` with `create`) with a key is known for 24 hours, past a restart, and is not among the 256 (ADR-0208): the board that
made it, the hub's or a machine's own, answers a repeat with the first task's id and makes nothing. The key counts for its project, and
on the hub for its person; it is at most 128 bytes (`protocol.invalid_message`, `field: idempotency_key`). An older board makes another
task. A terminal stream is
opened by sending `TerminalSubscribe` on a dynamic stream id (3+) chosen by the client (`ChatSubscribe` and `PreviewConnect` too; any
other command on a dynamic stream but `ControlAuth`, which only proves the connection, and any of these three on stream 1, is
`protocol.invalid_message` here as well). After the response the
node writes that terminal's frames on that stream. When the subscription asks for history (`history_lines`, ADR-0100 decision 2; 0
or absent asks for none, and a client that knows nothing of the field never gets any), they start with kind 4 history frames: ANSI
that puts the newest `min(history_lines, lines the node keeps)` scrollback lines (2000 kept today; at most 512 KiB, the oldest
dropped past that) into the client's scrollback at the size of the snapshot that follows. A kind 4 frame is at most 16 KiB and
is cut only between sequences and characters, never inside one; there are at most 32. Their shape: `CSI ? 1049 l`; full-screen
margins (`CSI r`), origin and insert off, autowrap on, a plain pen and ASCII in G0; `CSI 2 J`, then `CSI 3 J`; each line from the top
row with its colours and attributes (re-encoded from the node's cells; nothing the program printed is copied), a line the node holds
as wrapped without a line break (the newest line always ends in one); then the bottom row and one line feed per replayed line still
on the screen. Fed to an empty emulator of that size, its scrollback holds exactly the replayed lines and its screen is clear. No
history is sent while the program is on the alternate screen, or when the node keeps none. A client holds the kind 4 frames with
the snapshot and paints both once it has the size (the web window in one synchronized write, mode 2026), and never waits for
history: when sent, it always comes before the kind 1 it belongs to. A client asks for history only when its terminal has none of its
own: the web window asks for its history setting (1000 to 20 000 lines) on a first open, a reload or a remount and for 0 on a reconnect
or after falling behind; the terminal client asks for its scrollback (2000) on a fresh pane and for 0 when it watches again, and never
feeds history again when it feeds the last snapshot again on a resize (its full-screen terminal asks for none). History belongs to
the subscription it came on: a client drops it when that subscription ends (the connection lost, the relay ended) before its kind 1,
and never holds more than one replay. Then: kind 1 snapshot (ANSI that repaints the screen; ADR-0100 decision 1, in this order: the program's screen, `CSI ? 1049 h` or `l`; origin and insert off, a plain pen and ASCII in G0 shifted in (`ESC ( B`, SI); the screen cleared and every row drawn at an absolute position with its colours and attributes, except a row the node's emulator wrapped into, which the row above runs on into (drawn whole with autowrap on, `CSI ? 7 h`, and the whole screen as the scroll region, `CSI r`, when the emulator can say the program's), so the window keeps the wrap; every mode the node's emulator tracks as an explicit set or reset: mouse tracking 1000/1002/1003 (all reset, then the program's one), encodings 1005/1006 (the same), 1004, 1007, 2004, DECCKM, DECKPAM or DECKPNM, DECAWM, IRM, LNM and the kitty keyboard flags (`CSI < 32 u`, then `CSI = flags ; 1 u`; a client that writes the repaint to a user's own terminal, as `agora terminal attach` does, leaves that pop out, pushes an entry of its own and on detach pops it and the entries the program left pushed on the main screen); the scroll region (always: `CSI top ; bottom r`, or `CSI r` for the whole screen) and then origin mode (`CSI ? 6 h` when the program has it on and the cursor is inside the region; otherwise it stays off); the cursor's position (under origin mode relative to the top margin), visibility and shape (`CSI 0 SP q` when the program set none, keeping the window's own; mode 12 is never written); the program's current style last. Modes the node does not track (mouse 9, 1015, modifyOtherKeys, 47/1047) are left alone, though xterm.js switches 9 off on the 1000/1002/1003 resets; a client applies it all as ordinary ANSI), each one followed by kind 2 with the size it was painted at, kind 0 raw
output, kind 2 resize (cols, rows as u16 LE), kind 3 exit (i32 LE; negative = signal). A client takes the size of the kind 2 frame that follows a snapshot before it paints the snapshot (a snapshot is made at the node's size; parsed at another width it wraps and scrolls its first rows away); the web window waits for that frame, at most 150 ms. A client that falls behind
gets a fresh snapshot instead of the dropped output, never with history (a client that wants it subscribes again); it never slows the terminal. When the exit was among what it
missed it still gets the exit frame, with `i32::MIN` (unknown) when the node no longer has the code. A subscription to the terminal of an agent that ended is answered with the same frames (the history it asks for, kind 1, kind 2, kind 3) while the node keeps them (ADR-0100 Amendment C: in memory, 16 agents, 8 MiB, 24 hours, none while a restart may follow); input and resize are `agent.not_found`, and so is the subscription once nothing is kept. **A repaint on request** (ADR-0100 Amendment A, `terminal.repaint.v1`; named in its schema step and built in steps under t-4606): a client may send frame kind 5 on a terminal stream it subscribed, an encoded `TerminalRepaint` (empty today). The node then queues kind 1 and kind 2 behind what that subscription already holds, never in place of it, with at most one pending; a subscription that is behind gets the fresh snapshot above instead. A client sends it only when its hub's `Welcome` names `terminal.repaint.v1` and the terminal's node publishes it too (`NodeInfo.capabilities`); otherwise it watches again as before, with no timed fallback. The hub copies it only to a node whose link agreed the word and drops it otherwise, and a node that does not know the kind ignores it. Input and resize are ordinary
commands. Terminal ids are `t-<agent id>` (one terminal per agent). Implemented commands: `project.list`,
`agent.start`, `agent.stop`, `agent.prompt`, `terminal.input`, `terminal.resize`, `terminal.subscribe`; the rest
answer `protocol.capability_missing`. `agent.list` (ADR-0025) and `agent.kinds` (ADR-0030: the node's built-in and folder manifests and the ACP registry's converted ones (ADR-0092, kinds `registry-<id>`), one per kind (agent-manifest.md, "Where agent kinds come from"), with display name, integration level and whether the launch program is on `PATH`; invalid manifests omitted; `agora agent kinds`). ADR-0069 (capability `kinds.program`): each kind also names `program`, the file name the node looks for on its `PATH` (never a path, and never the node's `PATH` itself), so a kind that is not installed can say what is missing; `NodeOnline.binary` (and `NodeSnapshot.binary`, from the node's latest start) is the node's own executable only when its folder is not on the node's `PATH`, empty otherwise, so a client can say to run `agora` from that folder. It is a full path that may contain a user name: only the owner receives it whole; the hub sends members and viewers its file name alone (snapshot, live and replayed events alike), since any folder, the one it is in included, may be the user's home; the owner's client shows the last two components unless asked for the whole path. Old nodes send both empty. ADR-0069 Amendment B (capability `kinds.found_outside`, t-2572): `AgentKind.found_outside` (11), set only when `installed` is false, is the first folder of the node's fixed list of common program folders (one list per operating system, in `agora-platform`) that holds a runnable `program` and is not on the node's `PATH`, written home-relative (`~/.local/bin`); empty otherwise and from an old node. It is always one of the fixed strings, so the hub passes it to every role unchanged; the node's `PATH` is still never sent. `agora agent kinds` prints it as a fourth column. Golden fixtures: `schema/fixtures/kinds-found-outside/`.

**Control token (ADR-0082, `ControlAuth` = `CommandRequest` field 101, `message ControlAuth { string token }`, append-only).** On Linux, when the node's
policy confines agents (`sandbox` is not `off`), the node writes 32 random bytes, hex-encoded (64 characters), to `<home>/control.token`
(`<socket>.token` when the socket is not named `node.sock`; 0600, replaced at every start, removed when the node stops) and requires the first
request on every connection to be `ControlAuth`. Until it succeeds every other command answers `auth.unauthenticated`; a wrong token answers
`auth.unauthenticated` and the node closes the connection. A node that requires no token (not confining, or macOS and Windows) answers `ok` to any
`ControlAuth`; an older node answers `protocol.invalid_message` (it does not know the command), and a client takes either as "no token needed".
`agora_node::control::Client::connect` reads the file when it exists and presents it before returning, so callers keep their contract; a client
that cannot read the file (a confined agent) sends nothing and is refused at its first command. `ControlAuth` is accepted on the local socket
only: a hub-routed one is refused (`protocol.capability_missing`, `capability` = `control.auth`). The token is never logged, never in an event
and never sent to the hub. A script that speaks the protocol itself must read the file. Capability: none (a node that requires the token
says so with `auth.unauthenticated`).

**A mesh connection that waits.** The same machine serves each agent's mesh socket ([`mesh-tools.md`](mesh-tools.md)). When a new
connection there has waited 5 s for one thing before its first line is answered, the node's log has one line for that connection:
`mesh connection of <agent id>: no answer yet, waits_for=<word> waited_ms=<n>`. The word is `supervisor` (its lock is taken),
`agent_process` (the agent has no process just now, or the caller is not one its start named), `mesh` or `boards` (that lock is taken).
Nothing the client wrote is in the line.

## 5. Client state model

1. Client connects and receives `Snapshot { as_of_seq, projects, agents, terminals, approvals, ... }`.
2. Client subscribes to events after `as_of_seq` with optional filters (project, node).
3. Terminal output is not part of the snapshot; clients subscribe per terminal and receive a terminal
   snapshot first (format chosen by capability: `terminal.raw` or `terminal.cells`).
4. An approval waits from its `ApprovalRequested` until its `ApprovalResolved`. A node can record a request after its decision (a
   re-announcement that copied it before the decision was taken, or a request recorded after it was queued and decided), so an
   `ApprovalRequested` whose id the same machine's `ApprovalResolved` already decided is ignored (#1150): the hub's view remembers
   each machine's last 256 decided ids, folded from the log, so a rebuilt view agrees; the web window remembers the ones it saw
   since its snapshot. Such a late request also sends no notification and writes no second `agent.start.asked` audit row. A
   machine's decided ids are dropped when it is forgotten (`NodeForgotten`). The snapshot carries no decided ids, so a window whose
   snapshot falls between a decision and its late request still shows that card until its next snapshot.

## 6. Flow control and priorities

Per-stream credit-based flow control. Priority order: control > approvals > commands > events > terminal >
files. Slow clients get coalesced terminal updates (latest snapshot wins) rather than unbounded buffering. Relayed terminal and chat frames
to a window that pays with credits are paced by them (ADR-0139, "Window credits" above).

## 7. Compatibility

See ADR-0006. Hubs accept the current and previous generation (ADR-0019). Every published message has golden
fixtures in binary and JSON form.

### Chat transcript stream (ADR-0038)
`chat.subscribe { agent_id }` is sent on a dynamic stream like `terminal.subscribe` and routed by the hub the same way (a relay, not
stored). After the response the node writes on that stream: frame kind 10, an encoded `ChatSnapshot` (the transcript so far), then
frame kind 11, an encoded `ChatEntry` for each line added. Kind 3 closes a relay and is not used here. The node keeps the last 500
entries or 256 KiB of each chat agent's conversation in memory (one entry at most 16 KiB; the user's own requests are entries with
role USER; adapter items map to TEXT, TOOL_CALL as JSON, PLAN as lines, DIFF with its path, and NOTICE with `code` and `params` and
no text, ADR-0058). Entry ids increase per agent; a client ignores an id it already holds. The text is untrusted.

Older pages (ADR-0089 decision 4, M3.3): `chat.history { agent_id, before_entry_id, limit }` (`ChatHistory`, CommandRequest 166) is an
ordinary command, sent only to a node that offers `chat.history.v1` (the hub refuses it with `protocol.capability_missing` otherwise,
routes it like `chat.subscribe`'s scope and keeps nothing). The node answers `ChatHistoryResult { entries, more }` (CommandOk 73) from
the agent's transcript file: the entries older than `before_entry_id` (0: from the newest), newest first, at most `limit` (0 or more
than 200: 200) and 256 KiB of their JSON together (the newest one always sent), each redacted as the stream is; `more` says older ones
remain. An agent the node does not know is `agent.not_found`; one with no file gives an empty page. A window asks for the page before
the oldest entry it holds when the reader asks ("Load earlier messages").

A terminal agent's conversation (ADR-0168, t-5520): for an agent of a kind whose `AgentKind.transcript` (13) is true, on a node that
offers `chat.transcript.v1`, `chat.subscribe` and `chat.history` serve the conversation read from the session file the node's usage
reader bound to the agent's run, by the format its manifest's `[transcript]` names. The messages are unchanged. Entries are the same
kinds as an adapter's, and each id is the entry's position: the bound file's ordinal for the run (from 1) in the bits above 40, and
the record's byte offset in the low 40. So reading the file again gives the same ids, and a page read later never shows one twice.
A tool result updates its call's entry in place (ADR-0090). `chat.history` for such an agent reads further back in the same file
(the node keeps no copy of it). When the agent's tool deleted or rotated the file, the page ends with `more = false`. A file the node
cannot read gives `agent.transcript_unavailable` (`reason`: `gone`, `unreadable`, `too_long`, `link`): as the answer to `chat.history`, and
as a `CHAT_KIND_NOTICE` entry with that `code` in the stream, in place of the conversation. A node without the capability answers a
terminal agent's `chat.subscribe` with an empty snapshot, as before. The window then shows no Chat view.
The node reads the file only while someone follows the agent's conversation: a subscription first reads back from the file's end
(8 MiB at a time, at most 64 MiB, until the ring's 500 entries are found) on its own thread, never on the connection's reader; then
what the tool appends is read every 250 ms, at most 1 MiB an agent each time. A newer file the usage reader binds in the same run
(the tool started another session) takes the next ordinal and is read from its end. `chat.history` for such an
agent reads back from the place its `before_entry_id` names, at most 64 MiB for one page, off the connection's reader. A run's
earlier file is read on from its end once a later one's start is reached, and a stretch of 64 MiB with nothing to show ends the
history there (`more = false`). A line without its own time is timed when it is read, so its time on a page can differ from the
stream's. A tool result shown on the page joins its call when both are on that page. Pages follow a subscription: before any
`chat.subscribe` has opened the agent's conversation on this node, its `chat.history` is an empty page.

Earlier saved session (ADR-0089 decision 5, t-800): `ChatEarlierHistory` (`CommandRequest` 168, capability
`chat.history.earlier.v1`) uses the same routed agent scope, page budget and redaction as `ChatHistory`. It reads only the
node's saved predecessor file. Open with `before_entry_id = 0` and an empty `archive_version` (request field 4). For subsequent
pages send the oldest entry ID held and the 32-byte opaque `archive_version` (result field 3) from `ChatHistoryResult`.
The node computes it with a process-local random salt and the archive bytes. A replacement, removal or node restart invalidates
the version. An unavailable first page is `chat.history_unavailable`; an invalidated version is `chat.history_changed`.
A structurally invalid version is `protocol.invalid_message` with `field = archive_version`. An unsupported routed node gives
`protocol.capability_missing`. The hub relays the response and keeps no transcript.

What the stream carries is redacted (ADR-0089 Amendment A, #1147): the node replaces the values of the secrets it holds (8 bytes or
more: its secret store and the environment variables its policy passes to agents) by `<redacted>` in every entry and every version
it sends and in the snapshot, by the same rule and code as the file below. A field is redacted before it is first sent; never an
unredacted version first. What it does not cover is listed in the threat model (T61): a value's first 3 bytes or fewer can go before
the next words show the value goes on, and text sent before a value was added to the store stays as it was sent on streams already
open (a later snapshot replaces it). The agent's words (text and thinking)
are one stream: a value split between two entries is found whole, and words whose end is a part of a value (4 bytes or more) wait
until the next words show it is not one, until any other entry of the agent (so ids still increase on the stream), until its turn
ends, Start again or the ring's bound, or at most 300 ms (checked on the node's 100 ms tick), and then go with that part replaced. Words that cannot end in such a
part go at once, and a node that holds no value sends everything as it did. A snapshot leaves out the words still waiting; the stream
brings them. Unknown secrets are not found; a value added to the node's store is replaced live from the node's next read of its
values (at most a second later). The same values are replaced in the agent's own words the node records as hub events: on an approval
card, before it is queued (so the card and the signature over it hold the same words), an adapter's action, detail and always-option
label, a helper start's prompt and folder, and a skip card's option and value names; a mesh message's body, a task's title, a
handoff's summary and refs, and the names, descriptions and hints of the agent's modes, options and commands. Ids are kept; paths in
other events (a refused start's or an interrupted agent's folder, a skip card's folder) are not redacted (T61).

The node also writes each structured agent's transcript to its own disk (ADR-0089 decision 1, ADR-0104 C1:
`<data>/transcripts/<agent id>.jsonl`, owner-only, batched off the agent's path at most once a second or per 64 KiB, the node's own
secret values of 8 bytes or more replaced: whole anywhere, also when an agent's streamed text splits one between pieces, and as a piece of 4 bytes or more at a place the node cut a text; ids are never changed; see the threat model, T61). A node that takes an agent up from the holder, or resumes it (ADR-0060), fills the ring from the file's end
before it reads anything new, so the snapshot shows the earlier turns with their ids, and numbers on after the highest id the file
shows (a rotated file keeps that mark even when no whole entry fits): ids never start again at 1, unless the file was purged or
removed by retention. A tool call or a plan from before the restart is changed in place under its id. A permission entry
still pending in the file is shown cancelled (a request still open is asked again under a new approval id). A prompt still queued there
waits on when the prompts' own file has it for this very run (`<agent id>.prompts.json`, below); otherwise it is dropped with an
`adapter.queue_dropped` notice, one per prompt, which keeps the prompt's words in its text (F519067, `docs/specs/adapter-protocol.md`).
What became of a prompt in the prompts' file is read from the conversation's file, not from the entries shown, so one that waits behind a
long turn waits on although its entry is no longer shown.
What the file holds is held to the shapes and bounds of live entries before it is shown. An agent that loads its session on resume
replays its conversation (ACP `session/load`, passed on by `agora acp-bridge` as chat before it answers the session's start): the
node shows that replay only when it holds none of the conversation, so every turn appears once. A fresh start ("Start again") that went through begins a new file (the earlier
one is kept as `<agent id>.earlier.jsonl`, replacing an older one) and numbers on after the earlier session's ids; a refused resume
changes neither. A node that stops cleanly writes everything first, the words it held back included, with a secret value's start at
their end masked (ADR-0104 O2: `agora node` on `SIGTERM`, Unix). A node killed loses at most the last batch (up to a second), and while
it holds a secret value the agent's newest words it held back in a turn: those entries may have been shown live (redacted) and are
not in the file, and the next node may give their ids again; every client then holds the new node's snapshot, since a relay closes when its node
goes and a client subscribes again. When the history cannot be written (a full disk), the agent is not touched, its entries stay in
memory, and its conversation gets the notice `chat.history_not_saved` once (no parameters; only the node makes it). The node policy
`chat.history_max_bytes = N` (per agent; default and at most 32 MiB, 0 writes nothing) and `chat.history_days = N` (default and
at most 30; 0: as soon as the agent ended) bound it: over its size a file keeps its newest half, and a file is removed that many
days after its agent ended (as the node's session ledger says; after its last write for an agent the ledger no longer knows), not before
the machine's clock has run evenly for 15 minutes (a clock that reads far ahead for a while removes nothing), never
while the agent runs or is offered for Resume (2 GiB per node in all, the files of agents not kept first). A failed batch is not
written later. `agora history purge` removes every transcript. The two history commands above read pages while the files are retained.

ADR-0064: the node records the worktrees it makes for agents and removes one after its agents ended when nothing would be lost (see
the ADR's "Build status"), saying `WorktreeRemoved` for it. The node policy `workspaces.clean = auto | off` (default `auto`),
`workspaces.grace_hours = N` (default 24), `workspaces.max_gb = N` (default 50, 0: no cap), `workspaces.min_free_gb = N` (default
3, 0: never) and `workspaces.build_output = NAME, ...` (more build output folders removed from a left-behind worktree, Amendment A)
set it; over the cap or under the minimum a start that needs a new worktree is refused with `node.resource_limit`
(`resource` = `workspaces_gb` or `free_disk_gb`, `limit` in GB). `agora workspaces [clean]` lists and cleans them on the machine.

`MeshPost.refs` (ADR-0035, field 5): the sender's refs as written; the receiving broker qualifies them with the hub-vouched `origin`.
`MeshPost.message_id` (6), `reply_to` (7) and `reply_to_node` (8), ADR-0074: the sending node's id for the post, and the message it
answers as its original sender knows it (that node's id and the node). Optional; the hub forwards them as written, never writes them,
and refuses any longer than 64 bytes (`protocol.invalid_message`, `field`). The receiving node keeps `message_id` with the inbox item
and shows `reply_to` only for a message it sent to the post's `origin`, or as `<node>:<id>` for another node's (`docs/specs/mesh-tools.md`).
`MeshPost.post_id` (11), ADR-0147 Amendment B: the hub's id for one channel post, the same in every copy; see "The keys of an
agent's unread items" below.

`BoardCall` (command 62, node → hub on the stream-1 request path like `MeshPost`) and `BoardResult` (`CommandOk` field 16), ADR-0039: a mesh tool on a shared
project's board; see `docs/specs/mesh-tools.md#shared-board-adr-0039`. New error code `board.unavailable`. ADR-0112 adds one tool value, no new
message or field: `fleet_status` with an empty `project_id`, the hub's read-only view for agents of every machine whose link agreed on the capability and its running agents (Amendment A)
(`docs/specs/mesh-tools.md#the-hub-wide-view-adr-0112`). A hub that answers it offers the generation 1 capability
`mesh.fleet_status.v1`, and a node offers it when its policy allows (`mesh.fleet`); the hub answers on a solo hub, or when its owner
turned it on (`agora hub fleet on`), and otherwise with the tool error `board.not_allowed` (no parameters).

`BoardJoin` (command 66, hub → node only; a client's is refused) and `BoardJoinResult` (`CommandOk` field 20, with `BoardJoinLease` and `BoardJoinTask`), ADR-0039 amendment B: when a project becomes shared, the hub asks each node with a checkout for its unfinished local work and puts it on the board. A node that goes offline and comes back to a shared project is asked again, also when the hub records its end late, together with its next connection (#1036). Sent only to nodes that offer the capability `board.join`. The hub reserves a full legacy reply of up to 500 cards before sending, under the 1,500-active-card legacy ceiling. If the reservation fails, it audits the refusal and leaves the cards on the node.

`board.join.repeat.v1` (ADR-0125 Amendment D) means a node keeps the ordinary board's marked handover rows and can answer `BoardJoin` again with the same source IDs. The hub remembers each accepted source ID and its shared ID for 60 days in the same store transaction as the board changes. It chooses the repeat mode when asking the authenticated node, so a connection that ends after the answer cannot turn a repeated answer into a legacy join. A node that has not opened its kept-card file does not offer this capability. A hub without it receives each newly marked row once; the node leaves those rows set aside after that answer.
Each handed lease appears only in its first answer; the node's normal renewal covers an answer lost on the link. A repeated answer carries the marked cards without reintroducing a lease the shared board has since released.

`GrantCreate` (63), `GrantList` (64), `GrantRevoke` (65) and `GrantListResult` (`CommandOk` field 17), ADR-0041: user-signed grants for the commands a node's policy lists in `signed_commands`; see `docs/security/threat-model.md`. New error code `approval.grant_required` (`command`). The node answers them itself; the local control socket refuses them. A grant covers commands only while the device that signed it is still trusted on the node, in the same term and within its limits: when that device is removed or revoked, its endorsement runs out, or its limits no longer allow the grant's scope, the grant ends and `GrantList` no longer shows it; trusting the device again does not bring it back.
  The node also counts each accepted grant's remaining lifetime with a steady clock. Its signed wall end or that elapsed time, whichever
  arrives first, ends it for good while the node runs; a clock correction backward cannot restore it.
  ADR-0041 Amendment A: the node matches a `signed_commands` line and a grant's `commands` against the effect class "terminal input"
  (`terminal.input`, `agent.prompt` to a terminal agent, `task.dispatch`): naming any member covers all three; `GrantListResult` lists a
  grant's commands with the class spelled out. The signed bytes (`agora-grant-v1`) are unchanged.
  t-3777 (ADR-0049): a member's window sends them too, held to its projects by the hub. `GrantCreate` passes only for
  `project:<id>` of a project the member holds on that machine (folded as the machine folds it) or `agent:<id>` of an agent in one;
  `node` or any other scope is refused (`auth.forbidden`, `action` `GrantCreate`), and the machine still holds the signer's device to its
  own limits. `GrantList` reaches a member with only the grants of those scopes whose `signer_device_id` is one of the member's own
  devices (registered to them on this hub, `DeviceRegister`): not the owner's or another member's, no helper grant (ADR-0057) and no
  `remote_grants`. A member's `GrantRevoke` is sent on only after the hub has read that machine's `GrantList` and found exactly one grant
  of that id, one the member may see, and no helper or remote grant of the same id (the machine ends every grant of an id); any other id
  is refused alike. A viewer's
  `GrantCreate` and `GrantRevoke` stay refused.
  The machine itself refuses a `GrantCreate` whose `grant_id` a live helper grant (its approval id) or a live standing grant for another
  machine's starts holds (`protocol.invalid_message`, `field` `grant_id`, said after the signature is checked, as a replay is), so no
  typing or command grant ever shares an id with one, and a `GrantRevoke` of such an id ends only what holds it (agora-ac, t-3777).

### Agents that start agents (ADR-0057)

Capability `mesh.spawn` (offered by a node that has the mesh tools `agent_start`, `agent_wait` and `agent_output`; see
`mesh-tools.md`). All additions are new fields and one new event; nothing published changes meaning.

- `AgentStarted.parent_agent_id` (7) and `AgentSnapshot.parent_agent_id` (13): the agent on the same node that started this one
  through the mesh; empty when the user started it. Every `AgentStarted` the node sends for that agent (launch, restart, resync)
  carries it.
- An agent's request to start another is an `ApprovalRequested` with `action = "agent.start"`. Its `detail` is JSON with the keys
  `node`, `agent` (the asking agent), `agent_kind`, `kind` (to start), `folder` (canonical), `inside` (the folder is the asking
  agent's own folder or below it), `worktree` (the helper gets its own worktree of it), `depth` (the helper's depth),
  `grant_allowed` (a scoped grant may be given: inside, and not a shell or plain terminal program) and `prompt`
  (the first prompt in full, at most 16 KiB; a longer one is refused before anything is asked). Clients show all of it; the prompt
  is untrusted text written by an agent.
- The decision on an `agent.start` approval is signed over
  `agora-approval-start-v1 NUL node_id NUL approval_id NUL verdict NUL helper_grant NUL helpers_may_start NUL sha256(detail)`, where
  the verdict and `helpers_may_start` are the ASCII digits `0`/`1`, `helper_grant` is decimal and the hash is lowercase hex, instead of the ADR-0028 message. The node keeps the request it announced and starts the helper
  from that, so the signature binds exactly what the user was shown: a hub that changes the prompt, folder or kind on the way to the
  window, or adds or strips a grant on the way back, makes the signature fail.
- `ApprovalResolve.helper_grant` (5): with an approval, allows the asking agent up to this many helpers of the same kind in the same
  folder while it runs, this start included. `ApprovalResolve.helpers_may_start` (6): the helpers started under this decision may
  themselves ask (each of their starts still needs its own approval, and their helpers cannot ask further). Neither is honoured for
  a folder outside the asking agent's own. `ApprovalResolved.helper_grant` (4) and `.helpers_may_start` (5) record what was signed.
- `GrantList` lists live helper grants as `GrantInfo` with `commands = ["mesh.agent_start"]`, `scope = "agent:<id>"`, the new fields
  `kind` (6), `folder` (7) and `remaining` (8), and `expires_at_ms = 0` (it ends when the asking agent exits or is stopped, or when the device that signed it is no longer trusted in the
  same term or within its limits, audit F290). `GrantRevoke { grant_id }`
  with the approval id ends one.
- `AgentStop.stop_helpers` (2): also stop the helpers this agent started, and theirs. Old nodes ignore it.
- `AgentStartRefused` (event 65: `agent_id` of the asking agent, `kind`, `folder`, `code`, and since t-5916 `detail` (5): the param
  that decided it, `reason`, `limit` or `policy` as the asking agent received it, at most 32 bytes, empty for other codes): the node
  refused a start before asking the user (helper limit, depth, folder, rate, policy). Together with `ApprovalRequested`/`ApprovalResolved` and `AgentStarted` it
  is the audit trail of agent starts.

New error codes: `mesh.folder_not_allowed` (`folder`), `mesh.helper_limit` (`rule`, `limit`), `mesh.start_denied`
(`approval_id`).

`Snapshot.tasks` (8) and `Snapshot.leases` (9), ADR-0040: the shared boards' tasks and held paths, so a client that connects sees them before the next change.

The snapshot is one frame (at most 1 MiB, `DEFAULT_MAX_PAYLOAD`), whatever the view holds (G020). The hub encodes its other lists first,
then what cannot follow the snapshot: the projects with Review on, the handoff deliveries (the open ones first) and the recent messages
(their own 256 KiB at most), so a big board never crowds them out. Tasks and leases then go in whole, in order, while they fit, and never one whose element is over 4 KiB. Every task and lease left out
follows the snapshot, before any live event, as the hub's own event at the snapshot's `pos`: a `TaskChanged`, followed by that task's
board metadata (review, parent, anchor, pickup), or a `LeaseGranted`. A client applies a hub `TaskChanged` or `LeaseGranted` at its own
position as it applies the other board metadata that follows a snapshot. Such an event that is over one frame by itself has its title
or path cut on a character boundary, ending in `…` (a cut path no longer matches a later `LeaseReleased`, so that lease stays until the
next snapshot). If the other lists alone are over the frame, they keep whole items in this order until it is full: the pending
approvals first (a card left out could not be answered from that window), then nodes, agents, terminals, checkouts, worktrees,
workspaces, agent workspaces, sign-ins, the hub record. The rest is left out, and the hub logs `snapshot.cut[list=…,count=N]`. A member's window gets the same from its own cut of the view.

`Snapshot.recent_messages` (12), ADR-0103: the newest mesh messages the window may see, oldest first, each the stored event as it is
(`PositionedEvent`: its log position, at or before the snapshot's `pos`, and the `Event` with its producer, time and `MessagePosted`
body). The hub keeps, per project (`<node>/<project>`), the newest 50 `MessagePosted` events and at most 256 KiB of them encoded,
whichever is smaller, and at most 8 MiB over all projects (the oldest goes first; one message larger than 256 KiB alone is not kept).
A message goes to the ring of `<producer>/<from_agent_id>`'s project when that is an agent the hub knows (the sender's own copy), else
to the ring of `<producer>/<to>`'s project when that is one (a receiver's copy, each `#channel` copy), else to a ring that only the
owner reads; the hub never resolves an already-qualified `from` to another machine's agent. The rings are memory only, folded from the
events the hub applies, so a hub rebuilds them from its log at start. A window is sent the newest 50 it may see, then fewer until they
encode to at most 256 KiB together and fit in the space left in the 1 MiB snapshot frame after the other fields are encoded.
If no message fits, the field is empty. The owner is eligible for every ring; a member or viewer sees only the copies placed by their
sender in a granted project (the copies the live stream gives them); no message whose sender is a forgotten agent or under a forgotten machine, or that a
forgotten machine recorded (they come back with the machine). Copies are sent as stored: the window pairs the two copies of a message
between machines as it does live. A client folds them in as it folds a live `MessagePosted`, not by the position rule (their
positions are not after the snapshot's), each position once, and ignores any other body. No capability: an older window ignores the
field, an older hub sends none. These limits are hub constants, not policy.

### Notices, modes and models, context and cost (ADR-0058)

All additions; nothing published changed.

- **Notices.** `ChatKind.CHAT_KIND_NOTICE` (5) with `ChatEntry.code` (7) and `ChatEntry.params` (8, string map): something a person
  should know about the conversation (a failed, stopped or empty turn: `adapter.turn_failed` `{rpc_code}`, `adapter.turn_stopped`
  `{stop_reason}`, `adapter.turn_empty`; the agent exiting: `adapter.agent_exited` `{stage, exit_code?, stderr_tail}`). Clients
  render it from their locale files by its code (`notice-` + the code with `.` as `-`) and show an unknown code as a generic notice.
  The adapter's `NoticeItem` (`ChatAppendParams` field 6) is what the node turns into one, checked and bounded
  (`docs/specs/adapter-protocol.md`).
- **Modes and models.** Event `AgentSessionOptions` (`Event` field 37: `agent_id`, `modes[]`, `models[]` of `SessionOption { id, name,
  description, skips_permissions }`, `current_mode`, `current_model`) replaces the agent's previous report; the snapshot carries the
  last one in `AgentSnapshot` fields 14-17. A client offers the lists only when the agent reported them; a mode with
  `skips_permissions` needs the user's confirmation and is never chosen by default. Command `agent.set_mode` (`AgentSetMode`, as
  published: `agent_id`, `mode`) and the new `agent.set_model` (`AgentSetModel`, request field 86: `agent_id`, `model`) take one of the
  reported ids. Node capabilities `agent.set_mode` and `agent.set_model`: the hub refuses either command with
  `protocol.capability_missing` for a node that did not offer it and never forwards it; the node refuses it for an agent whose adapter
  did not declare the switch (`protocol.capability_missing`) and for an id the agent did not offer (`protocol.invalid_message`,
  `field` `mode` / `model`). Both commands are the user's own: viewers cannot send them, the hub audits every one like any routed
  command (action `AgentSetMode` / `AgentSetModel`, the node and the outcome), the event log records the new current mode or model,
  and no mesh tool lets an agent send them. They need no approval (ADR-0058's open questions).
- **Context and cost.** `AgentUsageReported` gains `cost_micros` (5, optional: the growth of the cost the agent reported itself, in
  micro-units of `currency`), `currency` (6, three letters), `context_tokens` (7) and `context_window` (8) (the context's level and
  size now; 0 when not reported). The hub keeps the last level and size and the sum of the reported cost per agent (a report in
  another currency starts the sum again) and puts them in `AgentSnapshot` fields 18-21. `usage.report` answers an agent's own cost
  in US dollars as its `micro_usd`, and estimates from the price table only for agents that reported none.
- **Start failures.** `agent.start` of an adapter agent whose adapter failed with a stable reason answers with that code instead of
  `internal`: `adapter.agent_exited` `{stage, exit_code, stderr_tail}` or `adapter.agent_refused` `{stage}` (`error-codes.md`).

### Session ledger and Resume (ADR-0060)

All additions; nothing published changed.

- **Ledger.** A node keeps `<data>/sessions/ledger.json` (folder `0700`, file `0600` on Unix, an owner-only ACL on Windows; replaced
  whole through a temporary file in the same folder and a rename; at most 512 entries, 4 MiB read; a write that would be larger leaves out the oldest ended entries first, then the oldest
  others, until it fits, and keeps the next id). Per agent: id, kind, project,
  folder (its workspace path or its own worktree), whether it is a directory agent (ADR-0052) and its separate worktree's Git root
  and branch, parent agent (ADR-0057), the agent's own session id once reported (`AgentSessionReported`), the launch options of
  ADR-0059 (recorded from `AgentStarted`, never applied by `agent.resume`: a resumed or restarted-again agent asks before acting,
  and its `AgentStarted` carries no options, so the "does not ask" badge goes), start time, last state, whether it ended, and when it was found interrupted. Never
  terminal contents, prompts, or secrets. A second copy beside it, `ledger-last.json`, is read only when the ledger is missing or is no
  ledger, and an agent known from it is taken up only as the very process it names (ADR-0079 Amendment A), or, when it names none yet, the one
  the row of its start names. It learns from the events the node records: written when an agent starts, reports its
  session and ends; a state change is written with the next write and when the node stops cleanly. The ledger also keeps the next
  agent id, so an id is never given twice across restarts. A file that cannot be read is renamed (`ledger.json.unreadable-<ms>`),
  never deleted. Entries are dropped 14 days after they were last touched (an interrupted one 14 days after it was found), not
  before the machine's clock has run evenly for 15 minutes.
- **Ended agents in `agent.list`** (#1120). A node lists in `agent.list` the agents its ledger keeps as ended, also those an earlier
  process of the node ran, as that process listed them: `running` false, the ledger's last state, its folder as `worktree_id`, no
  terminal and no restarts, whatever folder they ran in (a project worktree, a directory agent's folder or its separate worktree).
  An agent the supervisor knows is listed from the supervisor. Nothing is announced to the hub for them: the hub keeps its own closed
  agents. An interrupted agent is reported with `AgentInterrupted` (below) and is also listed in `AgentListResult.interrupted`
  (ADR-0107, field 2: each entry the `AgentInterrupted` the node announces for it, built by the same code, so `resumable` and
  `still_running` are what the window shows; oldest id first; an id the supervisor holds, one being resumed or started again, is in
  `agents` only; old nodes send none and old readers skip it). The list is in id order. An ended agent
  listed only from the ledger cannot be addressed: `agent.stop`, prompts and the other agent commands answer `agent.not_found`, and its
  folder is not a `worktree_id` the node accepts.
- **Interrupted.** An agent whose entry had not ended when the node started again was interrupted by the node stopping. Event
  `AgentInterrupted` (`Event` field 38: `agent_id`, `kind`, `project_id`, `folder`, `parent_agent_id`, `resumable`, `started_at_ms`,
  `interrupted_at_ms`, `last_state`) says so after the node's `NodeOnline`, and again in every resync announcement, until the agent
  is resumed or started again (its next `AgentStarted`) or no longer kept. `resumable` is true when the node has the agent's own
  session id and its kind can resume one (a manifest `[resume]` argv, or an adapter or ACP agent, whose bridge asks the agent for
  `session/load` when it offers `loadSession` and opens a new session otherwise). The hub keeps the agent with the closed ones
  (`running` false, state `done`, so it reads "finished") and adds `AgentSnapshot.interrupted` (40), `resumable` (41),
  `interrupted_at_ms` (42) and `folder` (43); its next `AgentStarted` clears them. An agent the hub never saw (its store was reset)
  is listed from the event alone. `agent.forget` works on it like on any closed agent.
- **Why it did not come back** (ADR-0205).
  `AgentInterrupted.not_brought_back` (13, snapshot `AgentSnapshot.not_brought_back` 72) says why the node did not bring the agent back
  by itself at this start: `not_covered` (its `resume` policy covers neither the kind nor the folder), `no_session` (it has no session
  id for it), `cooldown` (it brought it back by itself less than 10 minutes ago), `over_limit` (more agents waited than it brings back
  at one start) or `refused` (it tried, and `not_brought_back_code`, 14 and 73, is the refusal's error code, never its parameters).
  Empty means not said: an older node, an agent that still waits for its turn, or one whose last state the node could not write (ADR-0060
  Amendment D; the node's log names it). A reader takes a word it does not know as empty. What
  is offered still follows `resumable`. The next `AgentStarted` clears both. The event said again with the same `interrupted_at_ms`
  changes only what it says of the stop (the reason, `resumable`, `still_running`, `folder`), not the agent's unread mark, claims or times;
  a `refused` that comes after the agent has started again changes nothing. The first four are in the node's first `AgentInterrupted`
  after its start; only `refused` is said by repeating it. A resync announcement and `agent.list` say the reason again; an agent a
  person stopped (`stop_asked`) has none.
- **Still running.** The ledger also records each agent's pid, process group and start time. `AgentInterrupted.still_running` (10,
  snapshot `AgentSnapshot.still_running` 44) says its process from before the restart still runs (same pid, same start time; a node
  killed without stopping its agents). Then `agent.resume` answers `agent.still_running`, and `agent.stop` with its id ends exactly
  that process (its group when it leads one), with `stop_helpers` also its helpers that outlived the node, and says
  `AgentInterrupted` again without `still_running`; a pid whose start time or boot (Linux `boot_id`) differs is never signalled. Its
  program's name may differ from the recorded one (a launcher hands over to the agent's program): it is ended as what it is now. One that
  could not be ended stays recorded and listed, and the stop is refused. `agent.stop` of any interrupted agent succeeds: when its old process has ended meanwhile nothing is signalled, and it is
  announced again without `still_running`, so clients offer Resume and Start again. Not on Windows, where a node's agents end with it.
- **Kept through a restart** (ADR-0202 decision 3). `AgentStarted.kept` (44, snapshot `AgentSnapshot.kept` 79) says whether the run goes on
  when its node restarts: `YES` when a holder runs it, `NO` when the node itself does, unspecified from an older node. A window counts the
  two groups apart in its restart and update dialogs, and an agent whose node did not say as before (by its confinement and the machine's
  capabilities). `AgentInterrupted.kept` (15) is `YES` beside `still_running` when the holder the agent was in runs on: the node's next
  start takes it up. A reader takes a value it does not know as unspecified.
  A terminal agent's process is also written down as it is spawned, before the start is answered (t-6465, the node's
  `spawned-processes.json`, private, until the ledger holds it; on Linux before the agent's program runs, t-10976): a node killed before its next tick recorded the process leaves it found
  at the next start, as the interrupted agent's (`still_running`), or ended when the ledger says its agent was stopped or ended, holds
  no such agent, or holds another of its processes that still runs (each matched by pid, start time and boot, not by its name, which a
  launcher changes as it hands over to the agent's program, t-6472; a line in the node's log says so; one that still runs but could not
  be ended or recorded is kept for the start after). With the holder, an agent started just before the node went (killed or stopped)
  is taken up from the holder like the others, though the ledger names its holder only from a tick: its entry names no holder, and the
  record, or the process the ledger holds, names the very process the holder reports for it (pid, start time and boot); the holder is
  written then. One whose entry names another holder, or whose process neither names so, is ended as before (t-6472 follow-up).
- **Resume.** Command `agent.resume` (`AgentResume`, request field 87: `agent_id` (the node's own id), `new_session`,
  `authorization`) → `AgentLaunchResult` (Ok tag 19). Node capability `agent.resume`: the hub refuses the command with
  `protocol.capability_missing` for a node that did not offer it. Same agent id, same folder, same project, same kind. Without
  `new_session` the node runs the kind's `[resume]` argv with `{session_id}` replaced, or starts the adapter with the session to
  load; `agent.session_missing` when it has no session id or the kind cannot resume one. With `new_session` (Start again) it starts
  a new session of the same kind in the same folder and forgets the old session id. A person's `AgentResume` also takes an ended agent the ledger still keeps (stopped on request or ended by itself, ADR-0060
  Amendment C); the node's own resumes do not. Refusals: `agent.not_interrupted` (not held as
  interrupted or ended), `agent.folder_changed` (the folder is gone, or a directory agent's folder now has another project identity,
  ADR-0052, except for the continuations below), `agent.parent_not_running` (a helper is resumed only while the agent that started it runs; its grants and approvals are
  not restored), and the same node policy and limits as a start (`agent.sandbox_unavailable`, `node.resource_limit`, ...). ADR-0209 allows two changes on a continuation:
  the selected folder itself became a Git repository at the same canonical path (a repository above it does not count), or
  a repository without a remote gained one with the same root commit, including a registered checkout or its managed worktree.
  The project stays the one recorded at launch. This includes automatic resume, resume for mail and a fork that
  the node makes to continue a native session. It excludes Start again and a new launch that picks a conversation.
  An unreadable project file returns `protocol.invalid_message` with `field = resume_identity`. A resource shortage returns
  `node.resource_limit`. After correcting the problem the person can retry. Over the
  hub it is signed like `agent.launch`, with the same `DirectoryAuthorization` and message:
  `directory-action-v1\0node\0resume\0agent_id\0\0\0new_session\00\0nonce\0expires_at_ms` (operation `resume`, the agent's
  local id in the `path` field, kind and project empty, `option` the `new_session` flag, `identity_change` `0`); a hub cannot resume
  anything by itself. The local owner-only socket needs no signature (`agora agent resume AGENT_ID` sends it there, and with
  `--again` Start again, `new_session`; #1137). Viewers cannot send it, and the hub audits it like every routed command (action
  `AgentResume`).
- **Session ids.** Adapter and ACP agents report theirs (`session/reported`). A terminal agent's comes from its manifest's `[session]`
  (`docs/specs/agent-manifest.md`): an id the node chooses and passes at the first launch (Claude Code), or one read from the first line
  of the session file the agent writes (Codex), only when that cannot be confused with another agent's. Without either, a terminal
  agent is offered Start again only. A resumed helper keeps its parent (stopped with it, listed under it) but may not ask to start
  helpers and none of its parent's grants cover it until a new decision is signed.
- **Automatic resume.** The node's own `<data>/policy` may say `resume = auto` with `resume.kinds = a, b` and `resume.folders = /x,
  /y`: after a start, interrupted agents of a listed kind in a listed folder (or below it) that can resume their own session are
  resumed without anyone asking (a helper only after its parent was). Without a `resume.kinds` line the structured kinds (a manifest with
  `[structured.acp]`) are the listed kinds (ADR-0093 decision 5); a `resume.kinds` line, even an empty one, is the whole list. The default is `resume = ask`; any other value is `ask`. The
  hub cannot change it. `agora node run --resume auto` (ADR-0062 item 4, what `agora` passes when the owner answered yes) resumes
  every such agent whatever its kind and folder, but only when the policy has no `resume` line: a `resume` line always wins (`ask`
  stops it, `auto` keeps it to the listed kinds and folders). Either way at most 16 at one start, 8 at a time (the next round 5 s
  later), and never an agent the node brought back by itself in the last 10 minutes (`auto_resumed_at_ms` in the ledger). A folder the system
  gives no answer for (a network drive that is gone) holds the start up for 2 s at most, and the
  first agents' resume for 10 s: its agent waits, and once the folder answers the
  policy is read again before anything starts; one it does not cover then says `not_covered`.
  `resume.continue = on | off` (default on, wherever automatic resume is on; Amendment A of ADR-0060) decides whether an agent that was *working* when the node stopped is given its kind's one "carry on" message (`[resume] continue_argv`, `docs/specs/agent-manifest.md`) with that resume; never for an agent that was waiting for a person, idle, finished or unknown, never when a person pressed Resume, and once for each interruption. No command or message carries the policy line or the sentence.
  `resume.after_pause = off` (any word but `on`; default on, ADR-0210) forbids that paused agents go on by themselves after the machine was
  restarted, whatever a window asks; a person can still bring them back.

- **Permission mode on a cold resume (ADR-0060 Amendment B).** The node revalidates the owner's explicit launch options against the
  current manifest and its local policy. `resume.restore_permissions = false` disables the restoration. No resume command carries
  launch option IDs or confirmations. A helper or a resume triggered by mail cannot restore a permission-skipping choice from
  the ledger.
  `AgentStarted.resume_permission_reason` (43) and `AgentSnapshot.resume_permission_reason` (68) explain an omitted choice.
  The reason can be `policy_forbids`, `restore_disabled`, or `option_unavailable`. The usual `skips_permissions` field reflects the options actually used.
  The same checks apply when the owner sends `AgentResume` with `new_session` for an interrupted agent with no recorded native session id.
  Automatic resume requires a recorded native session id.

### Launch settings (ADR-0066)

All additions; nothing published changed.
- **What may be given.** `AgentKind.settings` (7) lists a kind's `[[launch.setting]]`s as `LaunchSettingSpec { id, label, values,
  default_value }` (the manifest's order; the arguments stay on the node). Old nodes send none.
- **The choice.** `AgentStart.settings` (9) and `AgentLaunch.settings` (9) carry `LaunchSetting { id, value }` pairs. The node checks
  them against its own manifest (`agent.setting_unknown {kind, setting}`, `agent.setting_invalid {kind, setting}`, nothing starts) and
  puts each value into its argument template as one argument (agent-manifest.md, "Launch settings").
- **Through the hub: signed.** Node capability `agent.launch_settings` (offered by a node that verifies the signatures below; the hub
  refuses a command with settings for a node without it, `protocol.capability_missing {capability: agent.launch_settings}`, instead
  of letting an older node start the agent with the tool's own defaults). `AgentLaunch` with settings is authorized over its own
  domain `directory-action-v4`: the `directory-action-v3` fields, then the settings, as a length-prefixed pair list (`<count>` then
  `:<id byte length>:<id>:<value byte length>:<value>` per pair, in the order the request carries them: `[("model","x")]` is
  `1:5:model:1:x`), before the nonce:

  ```
  directory-action-v4\0node\0launch\0path\0kind\0project_id\0option\0identity_change\0launch_options\0confirmed\0settings\0nonce\0expires_at_ms
  ```

  A launch with settings verifies only over v4; one without keeps `directory-action-v3` (options) or `-v1` exactly, so a hub can
  neither add, change, drop nor reorder a setting, and an older signature does not carry over. At most 8 settings, each id at most 64
  and each value at most 128 bytes, or the signature is refused. Shared vectors checked by the node, the terminal client and the web
  window: `schema/fixtures/signing/directory-action-v4.json`. A routed `AgentStart` with settings carries no signature and is
  refused (`agent.option_forbidden {kind, option: <setting id>, policy: signature}`); a grant never covers one. On the node's own
  control socket (the owner) no signature is needed. The audit trail's action reads `AgentLaunch[model=x,effort=high]`.
- **From an agent (`agent_start`, ADR-0057).** The mesh tool takes `settings: { <id>: <value> }`. The node checks them against its manifest
  for the kind before anyone is asked (the codes above; nothing is announced and nothing starts), puts them into the request in the
  manifest's order, and the `agent.start` approval's `detail` gains `settings`: a list of `{id, label, value}` (`label` is the
  manifest's Fluent id, e.g. `setting-model`; present only when there are settings, so a request without them is byte for byte what it was)
  and `grant_allowed` is `false` (a grant never covers a start with settings, and a later start with settings is always asked). The
  decision on such a request is signed over `agora-approval-start-v2`, which names the settings before the hash of the detail:

  ```
  agora-approval-start-v2\0node_id\0approval_id\0verdict\0helper_grant\0helpers_may_start\0settings\0sha256(detail)
  ```

  with `settings` as above (read from the detail's `settings`, the pairs `(id, value)` in the order listed). A request whose detail has
  settings is decided only over v2 (a client that signs the v1 message does not name the settings and is refused with
  `approval.signature_invalid`); one without keeps `agora-approval-start-v1`. Vectors: `schema/fixtures/signing/approval-start-v2.json`
  (node and web window). The helper starts with exactly the settings shown and signed, and with a launch option only as below. The node enforces "no grant" itself: a signed `helper_grant` or `helpers_may_start` on a request with settings is ignored.
- **Launch options from an agent (ADR-0059 decision 5).** The mesh tool takes `options: [<id>]`. The node checks them as a window's
  `AgentStart.launch_options` (`agent.option_invalid`, `agent.option_forbidden` from its own manifest and `skip_permissions` policy)
  before anyone is asked, and the `agent.start` detail gains `launch_options`: a list of `{id, label, skips_permissions}` in the
  manifest's order (`label` is the manifest's Fluent id; `skips_permissions` the manifest's word; present only when there are options)
  and `grant_allowed: false`. The decision on such a request is signed over

  ```
  agora-approval-start-v3\0node_id\0approval_id\0verdict\0helper_grant\0helpers_may_start\0settings\0launch_options\0sha256(detail)
  ```

  with `settings` as for v2 (`0` when there are none) and `launch_options` the ids as a length-prefixed list (`1:16:skip-permissions`),
  read from the detail in the order listed. A request with options is decided only over v3 (a v1 or v2 signature is refused with
  `approval.signature_invalid`). Vectors: `schema/fixtures/signing/approval-start-v3.json` (node, web window, terminal client). The
  signed decision is the confirmation of each option that skips permissions; clients show the same "act without asking?" confirmation
  before they sign an approval. The helper launches with exactly those ids, its `AgentStarted` carries `launch_options` and
  `skips_permissions`, and the node ignores a signed grant or `helpers_may_start` on it.
- **Clients.** The web start window and the TUI's approval card are built. The window offers each `AgentKind.settings` entry (a list only
  among its `values`; with no list a text box limited to the node's plain-token rule), sends nothing for "the agent's own default" (that
  `AgentLaunch` has no `settings` and is signed over `directory-action-v1`/`v3` as before) and signs the chosen pairs in the kind's order
  over `directory-action-v4`. The TUI card lists the settings under the request line and signs `agora-approval-start-v2` for an
  `agent.start` that carries them (v1 byte for byte without); there is no other message it signs for a start.
- **What is not built yet.** The model's price class on the card; settings are not kept across a node restart's resume. (The per-machine
  `start.models` allow-list was dropped on 2026-12-13, t-6765, ADR-0066: ADR-0059 launch-option grants remain the bound on starts.)

### Provider, model and effort (ADR-0123)

- `AgentKind.provider` (8): who serves the kind's models, from the manifest's `[agent] provider` (`[a-z0-9-]`, at most 32); empty when
  the manifest does not say.
- `AgentStarted.launch_settings` (35): the `LaunchSetting { id, value }` pairs (ADR-0066) the agent was started with, as the node
  applied them (at most 8, values at most 64 bytes), re-stated by a resume. `LaunchSetting` is defined in `common.proto` (it was in
  `commands.proto`; same name and wire).
- `AgentSnapshot.model` (49), `effort` (50), `config` (51, the last `AgentSessionConfig` options, at most 16) and `launch_settings`
  (52), filled by the hub's projection: `model` is the adapter's current model, else the model last reported with usage that counted
  tokens since the start, else the launch setting `model` (ADR-0123 Amendment A); `effort` is the THOUGHT_LEVEL option's current value, else the launch setting `effort`. The node fills
  `provider` from the manifest and `launch_settings` from the start (kept in its ledger for a take-up); the hub fills the snapshot.
- `AgentStarted.confinement` (37) and `confinement_on_restart` (38), `AgentSnapshot.confinement` (54) and `confinement_on_restart` (55)
  (t-577, ADR-0047): how the run is confined (`off`, `worktree`, `worktree-offline`; empty when not known: an older node, or a run
  taken up with no record of its launch) and, only when that is known and a new start would get another level now (the machine's
  policy changed since the run started), that level. The node fills both from its session ledger (a take-up re-states them); the hub
  keeps only those three words and fills the snapshot. The window shows "Confined to its folder" and, when the new level is
  stricter, that a new start applies it; nothing restarts by itself. Only the words leave the node, never its policy.

### Agent accounts from the window (ADR-0134 decision 4, M3.10)

All additions; nothing published changed. The accounts themselves are node-local (`agora node account`, ADR-0134 decisions 1 to 3
and Amendment A); this lets an owner window see them and choose one on launch. No folder, login, device code or provider identifier is
ever in a message.
- **Which kinds.** `AgentKind.accounts` (9): the node's manifest for the kind has `[accounts] config_dir_env`, so it can launch in an
  account of its own. Old nodes send false. A window offers the account row only for such a kind.
- **Capability `agent.accounts`** (node): it answers `AgentAccounts` and verifies `directory-action-v5`. The hub refuses either command
  for a node without it (`protocol.capability_missing {capability: agent.accounts}`).
- **The list.** `AgentAccounts { kind, authorization }` (`CommandRequest` 167) answers `AgentAccountsResult { accounts }` (`CommandOk`
  74): each `AgentAccount { id, kind, label, status, chosen }`, at most 64, in the node's order; `chosen` marks the account the kind
  launches with when a start names none (`agora node account use`). The authorization is signed over `directory-action-v1` with the
  operation `accounts`, the kind in the kind field, path and project empty and both flags `0`:
  `directory-action-v1\0node\0accounts\0\0kind\0\00\00\0nonce\0expires_at_ms`, with the same nonce cache and expiry as every directory
  action. The node requires a device marked as the owner's own and without a project limit (K17). It refuses other devices with
  `auth.forbidden {action: accounts}` after verifying the signature and before spending the nonce. The same rule applies to a
  `directory-action-v5` launch naming an account or `none`. The hub refuses these commands to members and viewers
  (`auth.forbidden {action: AgentAccounts}` or `auth.forbidden {action: AgentLaunch}`).
- **Status** (`AccountStatus`, ADR-0134 decision 3): the kind's bounded check, its output discarded. A result is kept 5 minutes and
  dropped when the account is added, signed in, trusted, removed or chosen; on a request, accounts of the kind without a fresh result
  are checked, at most 4 at once, and the answer waits at most 10 s: a check that has not ended says `ACCOUNT_STATUS_UNKNOWN` (and
  finishes into the cache). A kind without a check says `ACCOUNT_STATUS_UNAVAILABLE`. It is a hint, never a guarantee.
- **The choice.** `AgentLaunch.account_id` (10): empty launches as before (the node's choice for the kind, or the agent's ordinary
  configuration); an account id launches in that account or is refused with `agent.account_unavailable {kind, reason}`, never in
  another one or the ordinary configuration (`invalid`: not an account id; `missing`: no such account of that kind, or its folder is
  gone; and the reasons a node-side choice already has); `none` launches with the agent's ordinary configuration even when the node
  chose an account for the kind. The routed `AgentStart` has no such field, and an agent's `agent_start` (helpers) launches with the
  node's choice as before.
- **Signed: `directory-action-v5`.** A launch with an `account_id` is authorized over the `directory-action-v4` fields (options and
  settings as length-prefixed lists, `0` when empty), then the account as sent, before the nonce:

  ```
  directory-action-v5\0node\0launch\0path\0kind\0project_id\0option\0identity_change\0launch_options\0confirmed\0settings\0account\0nonce\0expires_at_ms
  ```

  It verifies only over v5; a launch without an account keeps `directory-action-v1`, `-v3` or `-v4` exactly, so a hub can neither add,
  swap nor drop an account, and an older signature does not carry over. Vectors: `schema/fixtures/signing/directory-action-v5.json`
  (node, terminal client, web window). On the node's own control socket the launch needs no signature, as before. The audit trail's
  action reads `AgentLaunch[account=acct-…]` (the opaque id).
- **Resume** keeps the account the run started with (the node's session ledger), never the kind's current choice or a later
  request: no silent switch of identity (ADR-0134 decision 5). An account removed since refuses the resume with
  `agent.account_unavailable {kind, reason: removed}`; the window then asks for a new start with an account chosen. A ledger entry
  from an older node, which names no account, resumes with the kind's current choice, as before.
- **Which account a run uses.** `AgentStarted.account_id` (39): the account the run started with, re-stated by a resume and kept
  through a crash restart; empty for the ordinary configuration or an older node. `AgentSnapshot.account_id` (56) carries it in a
  snapshot. The hub keeps only a well-formed id and sends either only to the owner's full window; members, viewers and scoped windows get
  them empty. An owner window shows the account's label from its `AgentAccounts` list.
- **The node's record** (`<data>/accounts/audit.log`) gets a `launch` row (id, kind, outcome) for a launch that named an account or
  resumed with a recorded one; never a path or a provider identifier. Threat model: T101.

### A kind's earlier conversations (ADR-0154)

All additions; nothing published changed. A start in a folder can continue one of the agent tool's own earlier conversations in that
folder instead of a new one. The conversations stay in the tool's own files on the node; only the owner's window sees the list, in a
command result the hub never stores.
- **Which kinds.** `AgentKind.sessions` (12): the node's manifest for the kind has `[sessions]` and `[resume] argv`
  (`docs/specs/agent-manifest.md`). Old nodes send false; a window offers only "New conversation" for such a kind.
- **Capability `agent.sessions.v1`** (node): it answers `AgentSessions` and verifies `directory-action-v6`. The hub refuses either command
  (`AgentSessions`, or an `AgentLaunch` with a `resume_session_id`) for a node without it
  (`protocol.capability_missing {capability: agent.sessions.v1}`).
- **The list.** `AgentSessions { kind, path, account_id, authorization }` (`CommandRequest` 188) answers
  `AgentSessionsResult { sessions }` (`CommandOk` 85), newest first, at most 50. Each `NativeSession` has `session_id` (the tool's own
  id, only one `argv_safe` accepts), `started_at_ms`, `updated_at_ms`, `size_bytes`, an optional `title` (the person's first message,
  hidden and control characters removed, at most 80 characters), and `open_state` with `open_agent_id`. The authorization is signed over
  `directory-action-v1` with the operation `sessions`, the folder in the path field, the kind in the kind field, project empty and both
  flags `0`. The node applies the folder checks of a launch (ADR-0052) and the owner-device rule of `AgentAccounts` (K17). It lists only
  files under the kind's store whose recorded folder is this one (names compared as the machine compares them: on Windows without
  case, t-2808), within the account's folder when `account_id` names one. Each
  read is bounded (at most 64 KiB of a file's head, 2 s a request); it follows no link out of the store, and skips an unreadable or odd
  file. Listing changes nothing: an account that is gone is refused as a start would refuse it, but without the account audit row or the
  folder move a start makes. The list is never in an event, a snapshot, the event store or an audit row. The hub forwards it only from the
  unscoped owner (`auth.forbidden {action: AgentSessions}` for members, viewers and an owner limited to projects).
- **Open in Agora** (`NativeSessionOpenState`): `running`, an agent of the node runs it; `still_running`, an agent the node lost track of
  may (ADR-0060); `interrupted`, an agent a restart stopped holds it, and its own Resume brings it back. Each of these names the agent in
  `open_agent_id`, and none of them can be started again. `recent`: no agent of the node has it, but it was written to within the last
  2 minutes. It may be open in another terminal, so a window warns and still allows it. `none`: none of these.
- **Starting one.** `AgentLaunch.resume_session_id` (11): empty starts a new conversation, as before. An id starts the kind's
  `[resume] argv` with it, plus the per-run flags of a new launch, and the chosen options and settings only where the manifest marks them
  valid on a resume. It never adds `[session] id_args` and never falls back to a new conversation. The node accepts only an id its own
  list returns at launch time for that kind, folder and account, else `agent.session_not_found {kind}`. It refuses an id that an agent of
  the node holds with `agent.session_in_use {agent_id}`. The new agent's ledger entry names the picked conversation, so its Resume works
  as for any other, and marks it as picked, so a resume that fails at once never starts a new conversation in its place, after a
  restart of the node too. The start uses the account the conversation was found in, even if the kind's chosen account changes in
  between. `AgentStart`, an agent's `agent_start` (helpers) and the node's control socket's unsigned path get no such field. The hub
  forwards a launch that carries one only from the unscoped owner (`auth.forbidden {action: AgentLaunch}` otherwise; a project-scoped
  member's scope also clears it).
- **Signed: `directory-action-v6`.** A launch with a `resume_session_id` is authorized over the `directory-action-v5` fields (the
  account as sent, empty when none), then the session id, before the nonce:

  ```
  directory-action-v6\0node\0launch\0path\0kind\0project_id\0option\0identity_change\0launch_options\0confirmed\0settings\0account\0session\0nonce\0expires_at_ms
  ```

  It verifies only over v6, and the node refuses a session id or account that contains NUL or is too long before building the message.
  The node verifies both the list's and a picked start's signature in its command handler, whether the command came through the hub or
  on its own socket, so each nonce is spent once and the local socket is held to the same signature. Neither takes the socket's
  idempotency replay: a retry of the same signed request is verified again and refused (`approval.signature_invalid`, its nonce is
  spent), never answered from the first attempt; a start that went through shows as its agent's events, and nothing starts twice.
  A launch without a session keeps `directory-action-v1`, `-v3`, `-v4` or `-v5` exactly, so a hub can neither add, swap nor drop a
  session. Vectors: `schema/fixtures/signing/directory-action-v6.json` (node, terminal client, web window). The audit trail's action reads
  `AgentLaunch[session=…]` (the tool's id, never a title). Threat model: T113.

### Default Claude Code account (ADR-0149, M3.10)

A hub owner can send `AgentDefaultLogin` to a specific machine advertising
`agent.default_login.v1`. Its `DirectoryAuthorization` signs `directory-action-v1`
with operation `default_login`, the target machine and requested kind, empty path and
project, and both flags off. For tool discovery, the owner signs
`default_login_kinds` with an empty kind. That reply lists up to 64 opted-in tool
kinds and display names without running their status commands. The node checks the signature, device scope, expiry and
single-use nonce even on its own control socket. A grant cannot substitute for the
signature. The hub refuses viewers, members and project-scoped requests.

`AgentLastReply` (`CommandRequest` 178) and `AgentLastReplyResult` (`CommandOk` 78), ADR-0150: the text of a terminal agent's last
reply. The node reads it from the session file its usage reader bound to the agent's run, as the kind's manifest `[reply]` says (from
the node step on), never from the screen: the agent's text parts after the person's last message that has text in it, joined in order
(no thinking, no tool call or output), at most 256 KiB of UTF-8 cut at the end on a character boundary (`cut`), with the session file's
time of the last of it (`at_ms`, 0 when unknown). `AgentKind.last_reply` (10) says a kind supports it. The hub routes it only to a node
with the capability `agent.last_reply.v1` (`protocol.capability_missing` otherwise) and allows it to whoever may watch that agent, a
viewer included (the agent's grant, as `ChatSubscribe`); the text is never stored on the hub, and the audit row names only the agent.
Refusals: `agent.reply_unsupported` (`kind`), `agent.no_reply` (`agent_id`). The window shows the text before it copies anything.

The response carries an `AccountStatus` and, for the default subscription configured
on that machine, a validated email of at most 254 bytes when the CLI supplies one.
The hub relays the response to the requesting session. The response is absent from
events, snapshots, shared state and the node's command reply cache. The node caches
the bounded probe in memory for up to five minutes. Plan limits retain their
machine-and-tool scope under ADR-0091.


### Launch options (ADR-0059)

All additions; nothing published changed. Node capability `agent.launch_options`.

- **What may be chosen.** `AgentKind.launch_options` (5) lists a kind's `[[launch.option]]`s as `LaunchOption { id, label,
  skips_permissions }` (the manifest's order; the arguments stay on the node). A window offers them only for a node with the
  capability; "Ask before acting" (no option) is always the default and a `skips_permissions` option is never preselected and needs the
  user's confirmation (the ADR-0058 dialog, Keep asking as the primary button).
- **The choice.** `AgentStart.launch_options` (7) and `AgentLaunch.launch_options` (7) name the chosen ids; `confirmed_launch_options`
  (8 on both) names those whose "Let the agent act without asking?" confirmation the window showed and the user accepted. Every id must
  be `[a-z0-9-]{1,32}` and declared by the node's manifest for the kind, at most 8, no repeats, and each confirmed id must be chosen;
  otherwise `agent.option_invalid {kind, option}` and nothing starts (so a `!` or `,` in an advertised id gets nowhere). Which options
  skip permissions is the node's own manifest's word: one not listed as confirmed is refused with `agent.option_unconfirmed {kind,
  option}`, so a hub that relays `AgentKind.launch_options` relabelled as harmless (the window asks nothing) gets the start refused.
  The window's list is a display hint only; windows drop advertised ids outside `[a-z0-9-]{1,32}` before offering them. The node adds
  the arguments to the launch command (terminal kinds) or the ACP server command (structured kinds) for the agent's whole life,
  restarts and resumes included. Through the hub, `AgentLaunch` with options or confirmations is authorized over its own domain,
  with both lists length-prefixed (`<count>` then `:<byte length>:<id>` per id: `["a","b"]` is `2:1:a:1:b`, `["a,b"]` is `1:3:a,b`):

  ```
  directory-action-v3\0node\0launch\0path\0kind\0project_id\0option\0identity_change\0launch_options\0confirmed\0nonce\0expires_at_ms
  ```

  Shared vectors checked by the node, the terminal client and the web window: `schema/fixtures/signing/directory-action-v3.json`.
  An `AgentLaunch` without either list keeps `directory-action-v1` exactly as published, so a hub can neither add, remove or swap an
  option nor add or strip a confirmation. A routed `AgentStart` with options carries no signature and is refused
  (`agent.option_forbidden` `{kind, option, policy: signature}`); a grant (ADR-0041) never covers one. On the node's own control
  socket (the owner) no signature is needed. An agent's `agent_start` helper (ADR-0057) never inherits an option; it gets one only
  when the user's signed decision names it (ADR-0059 decision 5, above).
- **Node policy.** `skip_permissions = forbid | allow | confined_only` (quoted or not) in the node's own policy file (default `allow`
  when there is no file; any other value, an unknown key, a line without `=`, or an existing file that cannot be read counts as
  `forbid`, and the node says `node.policy_not_understood` when it starts; the hub cannot change it). A start with a `skips_permissions` option that the policy does not allow is refused
  before anything starts with `agent.option_forbidden` `{kind, option, policy}` (`policy` is `forbid`, or `confined_only` when the
  agent's confinement, ADR-0047/0050, would not be active).
- **ACP registry kinds (ADR-0092, the maintainer's answers on #1133).**
  - *Always signed when they fetch.* A kind loaded from the registry's converted manifests (by origin, never by its `registry-` name
    alone) whose program is a package runner (`npx`, `uvx`, or any other of `registry_convert::PACKAGE_RUNNERS`, under any extension)
    fetches and runs code when it starts. A `registry-*` kind the node has not read yet (a manifest added after its folder was last
    read) is held to this too. Where the hub's commands enter the node, an unsigned
    routed `AgentStart` of one is refused with `node.policy_denied` `{node_id, rule: registry_signed_start, kind}`, whatever the
    node's `signed_commands` says and whatever grant is live (a grant lets the hub act for a while; it is not a person signing this
    start). It starts from a signed `AgentLaunch` (its `directory-action` signature names the kind), a helper start the person's signed
    decision approved (ADR-0057), a signed `AgentResume`, or the node's own control socket (the owner). The window always sends a
    signed launch; the terminal client's unsigned start in a project (`s`) sends the person to its signed folder start (`f`) for such
    a kind. A hand-made kind is never held to this, whatever its name or program, and neither is a registry kind that runs its own program
    (one the owner installed and the node finds on its `PATH`, with or without a SHA-256 in the registry: no code is fetched at start).
    An automatic resume the owner's `resume = auto` and `resume.kinds` lines name is the owner's own choice and is not refused.
  - *A policy line switches them off.* `agents.registry = on | off` (default `on`; quoted or not; any other value, or a policy file
    that cannot be read, counts as `off` and is a policy problem) and `agents.registry.deny = registry-a, registry-b` in the node's own
    policy file (names quoted or not; every deny line adds to the list; a name that is not one of this program's registry kinds is a
    policy problem). They apply to kinds of registry origin only.
    A registry kind switched off is not listed by `agent.kinds` and is not started by any path (`node.policy_denied`, rule
    `registry_off` or `registry_denied`, with `kind`); `agora doctor` says so (`registry-off`, `registry-denied`). Hand-made kinds are
    never affected. Read when the node starts.
  - *A terminal agent's own state reports (ADR-0118).* `agents.self_report = on | off` (default `on`; quoted or not; any other value,
    or a policy file that cannot be read, counts as `off` and is a policy problem). With it off the node gives no agent the report
    variables, writes no hooks or status line settings file and refuses every report (`agent.report_refused`, `reason = disabled`); it
    covers the plan limits a tool's status line reporter gives too (ADR-0091 step 4). Read when the node starts.
- **What everyone sees.** `AgentStarted.launch_options` (30) and `skips_permissions` (31), carried by the hub in `AgentSnapshot`
  fields 30 and 31 (30-39 are kept for ADR-0059): a "does not ask" badge on the agent in every client for its whole life. The hub's
  audit row for such a start names the options (action `AgentLaunch[skip-permissions]`).

### Devices (ADR-0061)

All additions; nothing published changed. A device is a signing key a person uses (a browser's WebCrypto key, the terminal client's
key; ES256, ADR-0028). The hub keeps each person's **registered** devices; a node trusts devices. The hub's list is only a list of
candidates: no message from the hub makes a node trust a device. A node trusts a device when its owner says yes on the machine
(`agora node trust ID KEY`, or the question `agora node enroll` and `agora node trust --from-hub` ask about the registered devices),
or when a device it already trusts signs an **endorsement** of it. The hub only carries endorsements and revocations.

- **Registration.** `DeviceRegister` (request field 88: `device_id`, `name`, `public_key`, `signed_at_ms`, `signature`) is sent by a
  signed-in client when it connects; the hub answers it itself and keeps the device under the session's person (`id`, name, key,
  created, last used, and the proof). It also keeps which sign-in it came in on (ADR-0203; table
  `session_devices`: the session token's hash and the device id, every device the session registered, in a standby's copy too); the
  pair goes when the session goes, and a session that has ended registers nothing (`auth.unauthenticated`). A `DeviceRevoke` ends, in
  the transaction that keeps the revocation, that person's sessions paired with the device, never the one that asks; their windows close
  at the next check, as after a sign-out, each with an audit row `session_end`. A standby's copy arrives table by table, so a takeover
  first ends every session paired with a removed device (one that removed its own device included). A device id matches `[A-Za-z0-9._-]{1,64}`, a name is at most 64 characters with no control,
  format, bidi or other hidden character (agora-core's list), a key is a 65-byte uncompressed P-256 point. **Proof of possession:**
  `signature` is the device's own ES256 signature by `public_key` over

  ```
  "agora-device-register-v1" 0x00 F(device_id) F(name) F(hex(public_key)) F(signed_at_ms)
  ```

  and `signed_at_ms` is within 10 minutes of the hub's clock (`device.signature_invalid` otherwise), so nobody can register a key they
  do not hold. `DeviceInfo.signed_at_ms` (10) and `registration_signature` (11) carry the proof to nodes, which verify it again before
  offering the device, so a hub cannot invent one either. (The person is not in the signed bytes: a browser does not know its hub-side
  id; the hub binds the device to the session's person, and nodes never rely on that binding for trust.) A device id stays bound to its
  key and its person: another key or another person under a registered id is refused with `device.key_mismatch`; sending it again
  updates the name and the time it was last used. At most 64 devices per person that are not revoked (`node.resource_limit`
  `{resource: devices}`); `agora hub devices forget ID` deletes a revoked one from the list (its revocations stay).
- **Listing.** `DeviceList` (request field 89) answers `DeviceListResult` (`CommandOk` field 22) with the caller's own devices
  (`DeviceInfo`: id, name, key, `created_ms`, `last_used_ms`, `user_id`, `approval_asked_ms`, `endorsed_by[]`, `revoked_ms`, and for a
  window, ADR-0203, `sign_ins`, the person's live sign-ins that registered it without the one that asks, and `same_sign_in[]`, their
  other devices those sign-ins registered: neither from an older hub nor in a list sent to a node). A node
  asks too, on a TLS connection made with its certificate whose first frame is that `CommandRequest` (stream 2, kind 0, before any
  `Hello`): the hub answers once with every registered device and closes it, so the node's own connection is not replaced. Nothing
  else is answered on such a connection (`protocol.invalid_message`); without a certificate it is refused like anything but
  enrollment. The hub offers the capability `device.list`. `EnrollResponse.devices` (4) carries the same list at enrollment. A node is
  sent only the devices of the people who may act on it: the owner (sessions without a person and people with the owner role) and
  every person with a grant on one of its projects (ADR-0049).
- **Asking.** `DeviceAskApproval` (request field 92: `device_id`, `signed_at_ms`, `signature`) marks one of the caller's devices as
  waiting for another of their devices (`approval_asked_ms`). It is signed by that device's registered key over
  `"agora-device-ask-v1" 0x00 F(device_id) F(signed_at_ms)`, at most 5 minutes from the hub's clock, so only the device itself can ask; the person's other devices list it and show a card. The first endorsement of it the hub carries
  clears the mark.
- **Endorsement.** `DeviceEndorse { endorsement }` (request field 90) from a client: the hub checks that both devices are the caller's,
  that the key is the registered one (`device.key_mismatch`), that it lasts at most 90 days and has not expired
  (`device.endorsement_expired`), and that it verifies under the endorser's registered key (`device.signature_invalid`; verified before
  it is stored), keeps it once (the same signature is not stored twice), and sends the same message to every connected node with the capability `device.trust`
  (for an endorsement that names machines, only to those), and again to each such node when it connects while it has not expired.
  A viewer cannot send it (`auth.forbidden`). The signed bytes (`DeviceEndorsement.signature`, ES256 r || s) are

  ```
  "agora-device-endorse-v1" 0x00 F(device_id) F(hex(public_key)) F(name) F(count of nodes) F(node)... F(issued_at_ms) F(expires_at_ms) F(endorser_device_id)
  ```

  where `F(x)` is the decimal byte length of `x`, `:`, then `x` in UTF-8; numbers are decimal and the key is lowercase hex. A node
  accepts it only when: the endorser is a device it trusts there (and that trust has not expired; `device.untrusted`), the signature
  verifies (`device.signature_invalid`), this node is in `nodes` or `nodes` is empty (`device.not_in_scope`), now is before
  `expires_at_ms`, `issued_at_ms` is at most 5 minutes ahead of the node's clock and `expires_at_ms - issued_at_ms` is at most 90 days
  (`device.endorsement_expired`), no revocation of the device was signed at or after `issued_at_ms` (`device.revoked`), and the node
  does not already trust that id with another key (`device.key_mismatch`). Its trust there begins at the earlier of `issued_at_ms`
  and the node's clock (a revocation signed now always wins over an endorsement dated ahead). A device the node's policy limits to
  some projects (ADR-0049) endorses only within them: the new device is limited to the same projects (written as `projects=` on its
  line, so it survives restarts), and a limited device revokes only itself or devices whose limits are within its own
  (`auth.forbidden` otherwise). A device's limit is the policy's line for it, what it inherited, and its endorser's limit as it is now
  (up the chain), all at once: the policy narrows, never widens, an inherited limit, and a demoted endorser takes the devices it
  endorsed down with it; a renewal by use happens only while the endorser's current limit still covers the device. For a device the node already trusts through an endorsement: its own endorser may renew it, also after it
  ran out, while that endorser's current limit still covers what it was given (it keeps its endorser and limits); another endorser
  may take it over only if its current limit covers both the device's current limit and its current endorser's, and only with an
  endorsement whose start (the earlier of its `issued_at_ms` and the node's clock) is at or after the device's trust ran out
  (its effective expiry, or its own expiry when its chain is broken);
  `auth.forbidden` otherwise. A limit naming a project the file cannot hold (empty, or with a comma or a space) refuses the endorsement
  (`node.policy_denied`, rule `device.projects`). A revocation dated more than 5 minutes ahead of the node's or the hub's clock is
  refused. The hub carries an endorsement only to machines the device's person may act on, a revocation to every machine. It then
  trusts the device until `expires_at_ms` (never
  longer than its endorser's own trust there), and each use of the device on that node renews it to 90 days from the use.
- **Revocation.** `DeviceRevoke { revocation }` (request field 91; answered with `DeviceRevokeResult { ended_sign_ins }`, result field
  118, 0 included; an older hub answers `Empty`, and an older window takes the new answer as done): both devices must
  be the caller's; the hub keeps it and sends it to every node with `device.trust`, now and whenever one connects. Signed bytes:

  ```
  "agora-device-revoke-v1" 0x00 F(device_id) F(issued_at_ms) F(revoker_device_id)
  ```

  The hub verifies it under the revoker's registered key before keeping it, keeps each signature once, at most 256 per person
  (`node.resource_limit` `{resource: revocations}`), and forgets one after 400 days (every endorsement signed before it expired long
  before). A node applies one signed by a device it trusts at once: the device is no longer trusted there if its trust there began
  (`since`) at or before `issued_at_ms`, and neither are the devices it endorsed; endorsements of it, and endorsements it signed, at or before `issued_at_ms`
  are refused from then on. A revocation sent again later never removes trust given after it (an endorsement signed later, or the
  owner trusting it again on the machine with `agora node trust ID KEY`). Because a revocation may be dated up to 5 minutes ahead of
  the node's clock, the node keeps each verified revocation dated ahead of its clock when it arrives, identified by the fields its
  revoker signed (`device_id`, `revoker_device_id`, `issued_at_ms`; never by the signature), in `<data>/device-revocations-ahead`
  (node-local, at most 256 lines, the earliest-dated dropped first; a line nobody overrode is dropped once the clock passes its date).
  The owner trusting the device on the machine overrides every such revocation of it dated at or after that trust began (ADR-0081):
  sent again, it removes nothing (the node logs `overridden`) for as long as that trust lasts, and the command says so. A revocation
  the node had not received before that, or one signed afterwards (another date or another revoker), applies by the date rule above.
  Trusting a device again keeps its revocation remembered, so endorsements of it and by it signed at or before that revocation stay
  refused.
- **Fingerprint.** What people compare: the first 12 bytes (96 bits) of the SHA-256 of the 65-byte key, lowercase hex in groups of 4
  hex digits joined by `-` (`f947-3cb5-e304-81be-ecf2-64cd`). Every client shows it wherever a device is named, computed by the client
  from the key itself, never taken from the hub.
- **Trusted devices.** Event `NodeTrustedDevices` (`Event` field 13: `device_ids[]`, sorted, never keys), produced by a node when it
  starts, whenever the set changes, and again in every announcement that restates the node (section 1); the hub keeps the last one per node in `NodeSnapshot.trusted_device_ids` (10), so a window can
  tell which machines trust its device. Node capability `device.trust`: the node verifies `DeviceEndorse` and `DeviceRevoke` and reports
  `NodeTrustedDevices`; the hub never sends either message to a node without it.

Shared vectors for the four signed messages and the fingerprint, checked by the node, the terminal client and the web window:
`schema/fixtures/signing/device-trust-v1.json`.

### The hub record (ADR-0086 step 2, M3.9)

All additions; nothing published changed. One hub, epoch 1: no takeover yet (ADR-0086 step 3). Nothing here is on an agent's path: a
node with no record, a refused record or no hub keeps its agents running.
- **The record** (`HubRecord`, devices.proto): `group_id` (32 lowercase hex, made once by the hub at its first start, kept in its
  `settings`, so `agora hub export` carries it), `epoch` (1 for the first hub, one more when another machine with another CA becomes
  the hub), `serial` (one more for each record of the same hub within an epoch), `hub_name`, `addresses` (`host:port`, at most 8, each a
  name in the hub's server certificate, in the order a node tries them), `ca_fingerprint` (SHA-256 of the CA certificate's DER, 64
  lowercase hex), `ca_cert_pem` (exactly one PEM block, the CA certificate that hashes to the fingerprint: a second certificate or any other block makes the record invalid, F2415), `previous_record_hash` (empty for the first), `issued_at_ms`,
  `signer_device_id`, `signature` (ES256, 64 bytes). Records are ordered by `(epoch, serial)` only. **A record does not expire**: it is
  in force until a newer one, and an expiry would cut a machine off its hub while the owner is away. **`issued_at_ms` is shown only**:
  no check reads it (order, not time, decides; a future-skew check would refuse a valid record from a device whose clock runs ahead, as
  ADR-0085 Amendment A had to allow for certificates).
- **Signed bytes** (`agora-hub-record-v1`, `agora_protocol::hub_record::signed_message`): the domain, one NUL byte, then `F(group_id)
  F(epoch) F(serial) F(hub_name) F(count of addresses)`, `F(address)` each in order, `F(ca_fingerprint) F(previous_record_hash)
  F(issued_at_ms) F(signer_device_id)`, where `F(x)` is the decimal byte length of `x`, `:`, then `x`, and numbers are canonical
  decimals. The PEM and the signature are not signed. **The record's hash** is SHA-256 of these bytes. Vectors:
  `schema/fixtures/signing/hub-record-v1.json`.
- **The takeover part** (ADR-0086 Amendment E, t-3558). Four additive fields turn automatic takeover on for three or more machines:
  `takeover_members` (12, `TakeoverMember`: `node_id` 1, `candidate` 2; the hub-capable machines other than the hub, in the owner's
  order; a candidate may take over, the others only vote and count toward the hub's lease), `auto_takeover_until_ms` (13, when the
  owner's permission ends, on each machine's own clock), `takeover_signature` (14, ES256 by the same `signer_device_id`) and
  `takeover_hub_node_id` (15, the hub's own machine, never a member). `takeover_signature` is over `agora-hub-record-takeover-v1`, one
  NUL byte, then `F(the record's agora-hub-record-v1 signed bytes)` as one field, `F(takeover_hub_node_id) F(count of members)`,
  `F(node_id) F(1 or 0)` for each member in order, and `F(auto_takeover_until_ms)`
  (`agora_protocol::hub_record::takeover_signed_message`; vectors `schema/fixtures/signing/hub-record-takeover-v1.json`). The record
  hash a vote names is SHA-256 of these bytes, so two records of one serial with another list or end never share it. `signature` stays
  over the v1 bytes, unchanged: a machine of an older build follows the record as before, and stripping the part only turns automatic
  takeover off. The part is in force only with a hub machine, at least two members, none repeated and none the hub machine, an end in
  the future and a takeover signature that verifies by the signer, one of the owner's devices not removed; otherwise it is off, which is
  never an error for the record (`agora_hub::hub_record::takeover_in_force`). A takeover's own record carries no takeover part.
  - **At the hub** (S3). A publish with any of the four fields is checked whole, else refused with `hub.record_invalid` and its `field`:
    `takeover_hub_node_id` (not this hub's own machine, or the hub has none), `takeover_members` (fewer than 2 or more than 16, none
    that may take over, one twice, the hub's machine, or a machine without a standby grant in force), `takeover_member_standby` (a listed machine's standby has
    not stated `hub.auto_takeover.v1` in its replication `Hello` since this hub started: refused until it connects again),
    `takeover_member_windows` (a Windows machine, or one whose system the hub never heard, listed as a candidate: it may only vote until
    ADR-0077 signing is live), `auto_takeover_until_ms` (not ahead, or more than 90 days ahead), `takeover_signature` (it does not
    verify). The same serial with another takeover part is `hub.record_conflict`. The hub's draft carries a part that has not ended
    into the next serial (without its signature), so the owner signs it again with any change; an ended part is not carried.
  - **The capability `hub.auto_takeover.v1`** is named; nobody states it yet. The hub and a standby state it together once a standby's
    machine both answers votes (S5a, built) and asks for them as a candidate (S6), and the window offers the list only to a hub that
    states it. Until then no hub takes a part.
  - **The hub lease** (S4). While the record in force has a part in force that names this hub's own machine (signed by one of the
    owner's devices that is not revoked, before its end), the hub counts itself and each listed member whose standby's replication
    connection sent it a frame within the last 60 s, on its monotonic clock, every second. Below a majority (`N / 2 + 1` of the members
    and the hub) it refuses a window's `Subscribe` and a machine's `Hello` with `hub.lease_lapsed`, and ends their open connections at
    the next recheck (10 s), until a majority is back. A machine's `Hello` that shows a newer epoch's record is read first, so a paused
    hub still steps down. A standby's replication connection is never refused: it is how the hub hears its members again. A hub that
    starts, or notices it was suspended (its wall clock ran 10 s or more ahead of its monotonic one), counts again before it serves: one
    started alone is paused until a majority of its members connects. Each change is an audit row (`hub.lease_lapsed[heard=K,of=N]`,
    `hub.lease_regained`) and a log line, and `agora status` says the hub is paused and what brings it back. At worst a hub that lost
    its majority has stopped serving after about 71 s (the 60 s window, one look, one recheck), before a candidate's 90 s of silence end.
  - **Turning it off on the hub's own machine** (S4b). A paused hub serves no window, so the owner can turn automatic takeover off there:
    `agora hub record --takeover-off` signs the next record, the one in force without its part, with that machine's terminal key (one of
    the owner's devices on this hub, not removed), writes it to `<hub dir>/record-offer` and waits up to 10 s for the answer. The hub
    looks for that file every second, paused or not; no socket is opened for it. It takes the record only when the file is a regular
    file that no other user can write (never through a link), at most 64 KiB, the record removes the part and changes nothing else
    (group, epoch, name, addresses, CA), and it passes the checks of a window's record (signed by one of the owner's devices, the next
    serial of the chain); it is then offered to the machines as one from a window is. Taken or refused, the file is removed (one that
    cannot be, such as a folder by that name, is refused once and then left alone until it is gone), the outcome
    is written to `<hub dir>/record-offer-result` and is an audit row (`hub.record_offer_taken[serial=N]`, `hub.record_offer_refused`
    with the error code and field), and `agora status` shows the last refusal and why. With the part gone the hub serves again at its
    next look.
  - **Turning it on from the hub's machine** (t-6136). `agora hub record --takeover MACHINE[,…] [--voter MACHINE[,…]] --days N`
    does what the owner's window does, over a session with the hub folder's token: `HubRecordDraft`, then the list (the
    `--takeover` machines as candidates in the order given, then the voters), `takeover_hub_node_id` (the machine the owner's snapshot
    marks `hub_local`) and `auto_takeover_until_ms` (now plus 1 to 90 days) set on the draft, both signatures by that machine's terminal
    key (`tui-device.p8`, one of the owner's devices on this hub, not removed; never made by the command) over the same bytes, then
    `HubRecordPublish`, which runs the checks above. Machines are named by node id, or by a host name or a given name that only one
    machine has. It refuses locally, before signing, a list of fewer than 2 or more than 16 machines, one named twice and the hub's own
    machine. It shows the
    list and the end and signs only after a yes or `--yes`. A paused hub serves no session, so there only `--takeover-off` works.
  - The votes travel over UDP (`AGORA-VOTE1`, docs/specs/pairing.md).
- **Who signs: one of the owner's own devices**, never the hub (its CA key is on the hub; a record the hub could sign would let a
  stolen hub machine or a copied database claim to be the hub). At the node the signer must, at the moment the record arrives:
  be in the node's trusted-devices file **as the owner's**: marked in `trusted-devices.owners` beside it (`<id> <key>`, counted only while
  the file trusts that id with that key; never a word on the device's line, which an older program would skip, so a put-back or a
  downgrade keeps every device). A node marks a device it trusts from the hub's list of the owner's devices with the person's yes at the
  machine, or one added by hand there; never another person's device trusted with `--include-others`, and never through an endorsement
  (its signed bytes name no person, so the node cannot tell the owner's new browser from another person's); a device trusted before the
  mark, or approved from another device, is marked by `agora node trust --from-hub`,
  not limited to some projects (ADR-0049), below the endorsement depth limit (as an endorser), and **not revoked at all**: a revocation
  of the signer refuses every record that arrives after it, whatever `issued_at_ms` says (a revoked device could otherwise backdate one).
  A record already kept stays in force when its signer is revoked later (it grants nothing by itself; the pinned CA still decides who can
  serve), but nothing new from that signer is taken.
- **Bound to what the machine joined:** the first record a node accepts must name the CA it pinned when it joined
  (`hub.record_other_group` otherwise); that fixes the group, and every later record must carry the same `group_id`. Until ADR-0086 step 3,
  every record must name a CA the node already pins.
- **Order:** a record not newer than the kept one is refused (`hub.record_stale`, with the kept pair): a replay or a rollback changes
  nothing. The same `(epoch, serial)` with the same hash is nothing new; with another hash it is a conflict (`hub.record_conflict`): both
  are refused, the kept one stays, and the owner is told. A newer record whose `previous_record_hash` is not the kept one's hash is taken
  when it passes every other check (a machine that missed one is not stuck), and the node notes the gap.
- **Commands.** `HubRecordDraft` (`CommandRequest` 169, the owner's window to the hub) answers `HubRecordDraftResult` (`CommandOk` 75):
  the record the hub would publish next, unsigned (its group, the next `(epoch, serial)`, its name, its addresses, its CA, the current
  hash). The owner's window shows it once as a card and signs it only when the owner confirms; nothing signs a record by itself.
  The window asks for the draft when it connects, when the record in force changes and every 10 minutes. It shows the card only when
  the draft differs from the record in force: another group, epoch, name, addresses (in order) or CA. The card shows the name, the
  addresses and the CA fingerprint as `agora hub fingerprint` prints it. "Not now" hides that draft for the rest of the window's
  session. On Confirm, the window sets `issued_at_ms` (the hub's clock) and `signer_device_id` (this device), then signs with this
  device's key (`apps/web/src/net/hubRecord.ts`, checked against the vectors). The card waits behind a device approval or an agent
  sign-in. A new CA fingerprint gets a plain warning, and its fingerprint is marked as changed: signing it tells every machine to
  follow a hub with that certificate. A new epoch is said to start a new chain of records. The window signs only a fingerprint of
  exactly 64 lowercase hex digits; any other it shows as it came and refuses. Screens: `docs/ux/screens/hub-record-{dark,light}.png`,
  `hub-record-ca-changed-{dark,light}.png`. On the hub machine, `agora hub record` prints the record in force (epoch, record, the
  owner's device that confirmed it, the name, each address, the CA fingerprint as `agora hub fingerprint` prints it), or that there is
  none yet, and a machine's claim of a newer epoch when one was written (`hub.newer_epoch_claim`).
  `HubRecordPublish` (170, the owner only) hands the signed record to the hub, which checks it as a node would against the owner's
  devices it knows, keeps it (`settings`), records `HubRecordPublished` (`Event` 116, producer `hub`) and offers it to the nodes:
  `HubRecordOffer` (171, hub to node, capability `hub.record`) on each connection and on each publish; the node answers empty or one of the
  codes above, and a refusal (or no answer within 30 s) is written to the hub's audit trail as `hub.record_offer[epoch=E,serial=S]`
  with the machine and the code. A window's own `HubRecordOffer` is refused (`auth.forbidden`). The record names, in the certificate's
  order, the names a machine on another host can dial with the hub's port: never `localhost`, a loopback, unspecified or link-local
  address; an IPv6 address in brackets.
- **Who sees it.** The record (its addresses are internal facts) is in the owner's full snapshot (`Snapshot.hub_record`, 16) and its
  events only; members, viewers and scoped windows never get it.
- **The node keeps** the record it accepted in its data folder (`<data>/hub-record`, protobuf, owner-only, written whole, read no
  larger than 64 KiB and never through a link), across restarts, states its epoch in its `Hello`, and shows it in `agora status`
  ("hub record: epoch E, record S, confirmed by your device D"). It dials the link's own address first, then each address of the
  record in order (`wss://<address>`), each still checked against the pinned CA and the certificate's names: a record gains a node
  more ways to its hub, never another hub. While the hub has been away for less than five minutes, an address that does not answer does
  not hold up the others: the next one starts after one second (or at once when the one before failed), at most three TCP connections
  are open at a time, and each is given up after three seconds (ten in every third round). Only the first that connects is secured and
  talked to, after the others are closed; if it is not the pinned hub, the round goes on with the rest. After five minutes the node
  dials one address after the other, each for up to 25 seconds. A node offers `hub.record` only where it can check one (its trusted devices and a data
  folder); a refused offer leaves the kept record as it was. The record is written durably (a torn file would read as none and drop the
  epoch the node states to 0). Every refusal goes to the node's log and its device-trust log (`hub_record <signer> by=hub
  <code>.e<epoch>.s<serial>`); a conflicting record or one of another Agora is also kept in `<data>/hub-record-refused` and shown by
  `agora status` with when and from which device, so the owner sees that someone offered one. A record refused because its signer is
  not trusted here as the owner's (`hub.record_untrusted`) is kept apart in `<data>/hub-record-untrusted` until a record is taken, and
  `agora status` and `agora doctor` say that this machine would not follow a takeover and how to trust the device. The offer refused for
  its signer is kept beside it (`<data>/hub-record-offered`, removed with it when a record is taken); while the node is linked it judges
  that offer again, as any offer, as soon as the trust files change (t-2416), so trusting the device takes the record without a restart
  or a new offer. A record whose signature verified but refused because this machine cannot read its `device-revocations` file whole
  (`device.trust_file_unreadable`, t-11955) is kept and noted the same way, with its own code, and `agora status` and `agora doctor`
  name the file to fix instead of the device to trust.
- **Joining another Agora leaves the record.** Beside the record the node notes the CA it was taken from (`<data>/hub-record.from`).
  `agora join` and `agora node enroll` to a hub with another CA than the record's rename the record and all that is noted beside it to
  `<name>.left-<fingerprint>.<seconds>` before they save the new link, so the old CA is never pinned again and the new hub is never told
  its epoch. A join that fails moves nothing, and joining the same hub again keeps the record. Before a dial, a kept record that names
  neither the CA pinned now nor the takeover of its hub is set aside in the same way (a join by an earlier version), never on a hub's
  word. `agora doctor` names each record set aside; Agora never reads or deletes it again.
- **Fencing.** `Hello.known_hub_epoch` (6): the highest epoch the sender accepted (0: none); `Welcome.hub_epoch` (6): the hub's own (0:
  none). A hub told of a higher epoch than its own refuses that connection with `hub.superseded {epoch}` (the node reads the code as the
  connection closes) and writes it to its log. It is that machine's claim, which the hub cannot check, so it is kept as one: the audit
  trail gets `hub.newer_epoch_claimed[epoch=N]` naming the machine, and the settings `hub.newer_epoch_claim` (`<epoch> <machine>`), each
  only when that machine's epoch differs from the last one written for it since the hub started, at most once a minute for one machine
  (machines that keep dialling write one row each). Whatever shows it
  says "machine <name> says it follows a newer hub (epoch N)", never that this hub is superseded. A node is never dropped without saying
  why. Windows send no `Hello`, so only machines fence. With one hub at epoch 1 this does not happen
  in use; it is there for ADR-0086 step 3.

### Hub takeover (ADR-0086 step 3, M3.9)

All additions; the design is `docs/design/hub-takeover.md`. Being built: until each part lands, a hub and a node behave as step 2
says, and the new fields are absent or ignored.
- **`Hello.hub_record`** (7, `HubRecord`): a machine's kept record, when it has one. A hub whose epoch is lower checks it as a machine
  would (an owner device of its own, not limited or revoked; its group; a higher epoch). If it holds, the hub steps down:
  - it records the record and an audit row;
  - it keeps its database as `superseded-<epoch>.db`;
  - it offers the record to its connected machines;
  - from then on it refuses every connection with `hub.superseded`, also after a restart. An enrollment attempt is answered `hub.superseded {epoch}` (or `hub.lease_lapsed` while an enforced lease is lost)
    before its code is looked at: the code is not spent, and no certificate of the old CA is issued.

  `known_hub_epoch` alone stays a claim (step 2).
- **A machine follows a takeover.** A record of a higher epoch may name a CA the machine does not pin yet:
  - the machine keeps the record, then pins that CA alone in its link folder (the one before kept as `ca.pem.before-<epoch>`, never
    read for trust), dials the record's addresses first, and renews its certificate there at once (`RenewRequest`, ADR-0085);
  - it refuses any hub whose `Welcome.hub_epoch` is below the epoch it follows (2 or more), whatever certificate that hub presents;
  - a machine with no record kept refuses such a record (`hub.record_other_group`); `agora node follow FILE` takes it after the
    person at the machine confirms the new hub's CA fingerprint (or names it with `--yes --fingerprint`).
- **The new hub and the old CA.** For 90 days after a takeover, the new hub accepts a client certificate of the previous CA only when
  all of these hold:
  - its serial is in the imported `devices` table, not revoked;
  - the SHA-256 of its public key equals the one recorded for that serial (`devices.csr_key_hash`, written at enrolment and on a
    machine's first connection).
- **Finding the hub again:** `AGORA-FIND1` and `GET /.well-known/agora/hub-record/<nonce>/<tag>` (`docs/specs/pairing.md`, vectors
  `schema/fixtures/signing/hub-find-v1.json`). `HubAnnouncement.epoch` (7) is set in answer to `AGORA-FIND1` only.
- **`agora hub takeover --from EXPORT`.** Before any change it refuses with `hub.takeover_no_record`, `hub.takeover_not_owner`
  (`device_id`), `hub.takeover_other_group` or `hub.takeover_serving`.

### The audit hash chain (ADR-0086 Amendment B, t-947)

- **What it is.** From schema 26 the hub links every audit row, and the one change a row may have (its outcome leaving `sent`), in the
  append-only table `audit_chain`: each link is SHA-256 of `agora-audit-chain-v1`, a NUL byte, the previous link's 32 bytes and the
  covered fields as `F(x)` (`crates/agora-hub/src/audit_chain.rs` holds the format and its byte test). It is written in the same
  transaction as the row, and it moves with `agora hub export`, `import` and `takeover` (the takeover's own row links to the last link
  of the hub before). An import refuses a file of schema 26 or newer whose chain does not hold. Threat model T108.
- **Terminal input, one row per terminal and minute (K14).** Input that is unsigned, answered `ok`, and to an agent with nothing waiting
  for an answer is counted in the hub's memory and written once its minute has closed: one row, `action` `TerminalInput[count=N]`, `at_ms`
  the minute's start, `outcome` `ok`, the terminal's machine, project and agent as before; the JSON of `agora hub audit export` and the
  window's Activity also carry `"count": N`. Everything else (signed input, a refusal or failure, input while the agent is blocked or a
  request of its is open, input before the hub has known the agent's current state for 5 s of its clock, input whose agent changed
  state before its answer, every other command) is its own row as before. An input answered after its minute was written (a 5 s write,
  a stop or a step down between its send and its answer) counts in the first minute still open, never in a second row of the written
  one (F2450). An input still in flight when the hub stops leaves no row.
  A row is linked when it is written, so in link order a minute's row can follow rows of a later `at_ms`; the Activity sorts by time. The hub writes closed minutes every 5 s, and all open ones
  on a clean stop (within 2 s) and before it steps down; at most 4096 minutes are open, past that the oldest are written early. A copy
  taken by another process misses at most the open minute and 5 s; a crash loses the open minute's counts (threat model T108).
- **`agora hub audit verify [SEQ:HEX] [--allow-unlinked]`.** Opens the hub's database read only and checks the chain link by link;
  prints the last link as `SEQ:HEX` (keep it elsewhere: a later `verify SEQ:HEX` says whether it is still on the chain) and every row
  adopted late (written by an older Agora during an update and linked at the next start). Exit codes: **0** the chain holds (and the
  given link is on it); **1** it does not: a break (named: order, hash, missing row, sequence, changed, unlinked, malformed link, chain
  table removed, trail table removed or its columns changed), rows or outcomes written without a link (with their ids; `--allow-unlinked` accepts them during an update), or the
  given link is not on the chain; **2** a malformed `SEQ:HEX` or wrong arguments; **3** the database cannot be read.

### The standby grant (ADR-0086 Amendment B, t-947)

- **What it is.** The owner's permission for one enrolled machine to keep a standby copy of the hub, or its withdrawal: `StandbyGrant`
  (devices.proto) `{ group_id, node_id, allowed, serial, issued_at_ms, signer_device_id, signature }`, signed by one of the owner's own
  devices (never by the hub) over `agora-standby-grant-v1`, a NUL byte, then `F(group_id) F(node_id) F(allowed) F(serial)
  F(issued_at_ms) F(signer_device_id)` with `allowed` as `1` or `0` (`agora_protocol::standby_grant`, vectors
  `schema/fixtures/standby-grant/signing-v1.json`). ES256, 64 bytes.
- **Order.** Per machine, `serial` is one more than the last grant or withdrawal the hub took (1 for the first): an old grant replayed
  after a withdrawal is refused (`hub.standby_stale`, naming the next serial). The serial is the only guard against a replay:
  `issued_at_ms` is shown, never checked. Past the last serial there is no next one (`hub.standby_invalid`, `field` `serial`).
- **Commands** (capability `hub.standby.v1`, answered by the hub itself for the owner of the whole hub only; `target_node` empty):
  `StandbyGrantDraft { node_id, allowed }` (CommandRequest 180) answers `StandbyGrantDraftResult { grant }` (CommandOk 80) with the
  group, the next serial and the hub's time; the window or `agora hub standby` fills `signer_device_id` and signs. `StandbyGrantSet
  { grant }` (CommandRequest 181) is checked (shape, this group, a machine with a node certificate of this hub that is not revoked, the
  next serial, a signature by one of the owner's own devices that is not revoked) and answered ok; refusals: `hub.standby_invalid`
  (`field`), `hub.standby_untrusted` (`device_id`), `hub.standby_stale` (`serial`), `hub.standby_unknown_machine` (`node_id`),
  `hub.standby_other_group`, `auth.forbidden` for anyone but the owner. A taken grant is one event of the hub's log, `StandbyGrantChanged`
  (Event 120, the owner's full windows only; one append, so a grant is taken entirely or not at all, and an export and a takeover carry
  it): the hub's view rebuilt from the log is the only place it is kept, shown in the owner's snapshot as `NodeSnapshot.standby_grant` (25), and audited as `standby.allow[device=D]` or
  `standby.withdraw[device=D]` with the machine as the row's node (a refused set: `standby.set` with its code).
- **In force.** A taken grant lets its machine keep a copy only while it allows, its signer is still one of the owner's own devices that
  is not revoked, and the machine has held a node certificate of this hub without a gap since the hub took it (its event's time):
  removing or revoking the signing device ends its grants, and so does revoking the machine (enrolled again under the same name it needs
  a new grant; a certificate renewal, ADR-0085, overlaps the old one and leaves no gap). The owner allows the machine again from a device
  they hold. The replication server (step 4) checks this each time it serves the standby and stops
  serving one whose grant is no longer in force. The standby deletes its copy only on the owner-signed withdrawal (which it checks
  against its machine's owner devices, and not older than the grants it has seen); any other refusal, its own machine's revocation
  included, only stops it, and it keeps its copy, marked (section "Replication").
- **The hub CLI's direct writers wait for a standby (ADR-0086 Amendment C).** `StandbyFlush { action }` (CommandRequest 184), answered by
  the hub itself for the owner of the whole hub only (`auth.forbidden` for a member, a viewer or a scoped owner; `target_node` empty,
  else `protocol.invalid_message` `field` `target_node`), as `StandbyFlushResult { outcome }` (CommandOk 82). `action` is one of the six
  writers that change `hub.db` themselves (`USER_ADD`, `USER_ROLE`, `USER_REMOVE`, `USER_GRANT`, `USER_REVOKE`, `DEVICE_FORGET`); an
  unspecified or unknown one is refused (`protocol.invalid_message` `field` `action`). The hub asks every attached standby for a feed
  round, reads its log's position after that, and waits at most 2 s for a standby holding both: `REPLICATED`, `NO_STANDBY` (none
  attached, answered at once) or `NOT_REPLICATED`, the last audited `standby.not_replicated[action=cli.<action>]` (`cli.user_add` …
  `cli.device_forget`) at most once an hour per action. It changes nothing. Each of the six commands asks it once its write is
  committed (t-2320), signed in as `agora pair` is (`<hub dir>/listen`, `ca.pem` as the pin, the folder's token), and says the outcome;
  an older hub that does not know the command refuses it as a request without a command, and the command says the standby gets the
  change at the next feed round.
- **`agora hub standby allow|withdraw MACHINE | list`.** On the hub's machine: asks the running hub as its owner (the hub folder's
  token), signs with this machine's terminal key (`tui-device.p8`, which must be one of the owner's devices); `list` reads the kept
  grants and says whether each is in force.

### Replication (ADR-0086 step 4, t-947)

A standby machine keeps a copy of the hub seconds behind (docs/design/hub-replication.md). Wire types in `replica.proto`. Built: the
hub's side (t-947 slice 4b, `crates/agora-hub/src/server/replica.rs`, `crates/agora-hub/src/replica.rs`; capability `hub.replica.v1`)
and the standby's (slice 4c1, `agora hub standby run`: `crates/agora-hub/src/standby_client.rs`, `standby_copy.rs`,
`crates/agora/src/standbyrun.rs`); the waiting described in ADR-0086 section 2 and the takeover from the copy come in later slices.

- **The connection.** The standby dials the hub as its machine's node does (the same address, the machine's own node certificate,
  the pinned CA) on a connection of its own and sends `Hello` with `role` `ROLE_STANDBY` (4) on stream 0; the hub answers `Welcome`.
  Everything after it is on **stream 2 of that connection only**, each frame an encoded message with its own kind
  (`agora_protocol::frame::kinds`): `REPLICA_HELLO` 10 (`ReplicaHello`, standby to hub, first), `REPLICA_WELCOME` 11, `REPLICA_REFUSED`
  12, `REPLICA_EVENTS` 13, `REPLICA_SNAPSHOT_CHUNK` 14, `REPLICA_TABLE` 15 (hub to standby), `REPLICA_ACK` 16 (standby to hub). No new
  stream id: the connection's role gives stream 2 this meaning, and the kinds sit above stream 2's others (0 to 6) so a frame is never
  read as both. A node's link or a window's connection that receives a frame of kind 10 to 16 on stream 2 ends with
  `protocol.invalid_message`. A hub that does not know `ROLE_STANDBY` refuses the `Hello`.
- **Who is served.** Only a machine whose standby grant is in force (section "The standby grant") and whose connecting certificate is
  not revoked (a certificate of the CA before a takeover is refused), checked when the conversation starts, before every batch the hub
  sends (an events frame, a snapshot chunk, a feed round) and at least every second when idle; so a withdrawal, a removed signer or a
  revoked machine ends the stream within one batch or a second. Otherwise `ReplicaRefused { error: hub.standby_not_allowed, withdrawal }`
  and the connection ends. A hub that steps down for a takeover's record stops serving its standbys the same way
  (`hub.superseded`). The check is made after the frame has room to wait in and before it is handed over, with room for one frame,
  so after a cutoff at most the frame being sent and the one waiting leave. A hub serves at most 4 standbys, one conversation per
  machine: a second for the same machine or a fifth machine gets `ReplicaRefused { error: rate.limited { limit } }` before anything
  is read for it.
  `withdrawal` is the owner-signed grant with `allowed` false when the machine's latest grant is one: the standby deletes its copy only
  after checking that signature against its machine's owner devices. Without it the standby stops and keeps its copy, marked "not
  allowed by the hub since …" (a hub restored from an older export, or one that lies, cannot make a standby throw its copy away).
- **Continued or a snapshot.** The hub continues a copy only when `ReplicaHello` names its group and its epoch and positions not
  ahead of its own (the log, the audit trail, the audit chain); otherwise `ReplicaWelcome.snapshot`. *ADR-0086 Amendment D (t-2320):*
  with the capability `hub.replica.head.v1` agreed by both (a standby and the hub of this build offer it), the hub also continues
  a copy only when `ReplicaHello.last_event_hash` (8) equals the hash of its own event at `after_pos` (SHA-256 over
  `agora-replica-last-event-v1`, a NUL byte, `after_pos` as 8 bytes big-endian, F(producer), `seq` and `at_ms` as 8 bytes big-endian,
  F(the event encoded again with those three set from the log): `agora_hub::replica::last_event_hash`, empty for no event), and
  `ReplicaEvents.head_pos` (2) carries the hub's last position when it read the page (never below the frame's last position). The
  standby keeps that head once the frame is committed and marks it as carried on the stream (`head-stream`), so a takeover knows the
  copy's lag at its last contact. An older standby sends no hash and an older hub no head; neither changes what the other does.
  `schema_version` is the version the standby's Agora writes; another than the hub's is
  refused (`hub.standby_schema`).
- **Events.** `ReplicaEvents` carries stored events after the standby's position as `PositionedEvent`s, in order, `pos`,
  `producer_id`, `seq` and `at_ms` as the hub's log holds them (a payload that does not decode is carried as those alone, so the copy
  has no hole), as many as fit half a frame; the standby appends each at that position and treats a gap as a resync, never a hole. The
  hub looks for new events every 50 ms (SQLite's `data_version`, no table read).
- **Snapshot.** When the standby's copy cannot be continued (`ReplicaWelcome.snapshot`: none, another group, a position the hub does
  not know or is ahead of it), the hub sends an export of itself (the exported tables only, made by `VACUUM INTO` from a read-only connection, never a
  copy of its files) as `ReplicaSnapshotChunk`s of 512 KiB in order, the last one with the SHA-256 of the whole file; then the events after
  its last position. It is made in `replica/` in the hub's folder (which only its user can enter), one at a time for the whole hub, and
  deleted once sent (an export that fails removes what it made: a half-made copy holds the tables an export leaves out). `agora hub
  run` makes `replica/` private itself (0700, an owner-only ACL) and clears what a hub that stopped while sending one left, at its
  start only, never while it serves.
- **Tables.** `ReplicaTable` carries one exported table (its name is checked against the export's list) as typed rows
  (`ReplicaCell`: null, integer, real, text, blob) with its columns (`PRAGMA table_info` order): every 4 s, whole when its digest
  changed since the standby last had it (the digest computed as the rows go by, the rows read, in one statement, only for a table
  that changed), in parts that each fit half a frame, the digest on the part with `last`, and replaced in one
  transaction once that part arrived; a standby refuses a name outside the list or columns that differ from its own. The digest is
  SHA-256 over `agora-replica-table-v1`, a NUL byte, F(name), the number of columns as 8 bytes big-endian and F(each column), then each
  cell of each row in primary-key order (`rowid` order for a table without one, the standby inserting the rows in the order sent) as a
  type byte and its value: 0 null; 1 integer, 8 bytes big-endian; 2 real, its IEEE-754 bits big-endian; 3 text, F(bytes); 4 blob,
  F(bytes); F(x) is x's length as 8 bytes big-endian, then x (`agora_hub::replica::TableDigest`). The standby computes it over the rows
  it applied. `audit` and `audit_chain` come by their tail (`append`: rows after the standby's `audit_after_id` / `chain_after_seq`,
  read together so a link never comes before its row, 2000 a round each); the standby applies an `outcome` link as the change of that
  row's `outcome` and `signer_verified` from `sent` (nothing when the row already holds them). `schema_version` says which tables and
  columns the feed carries (`store::REPLICA_SCHEMA`, not the store file's own version): a standby in another one stops applying
  (`hub.standby_schema`). A table holding a row no frame can carry (a record past the frame
  limit) is not sent: the conversation ends there, the hub audits `standby.table_too_large[table=…]` (outcome `snapshot`, or
  `snapshot_later` within 10 minutes of the last snapshot so given), and answers that machine's next `ReplicaHello` with `snapshot`,
  at most once in 10 minutes (t-3446).
- **Rounds.** Every frame of a feed round carries that round in `feed_seq`; the round's last frame (a table's last part or a tail) also
  carries `round_last`. The standby counts the round as applied, in what it acknowledges and in its next `ReplicaHello`, only once it
  committed that frame, so an acknowledgement never claims a round whose rows are still on their way.
- **Acknowledgements.** `ReplicaAck { pos, feed_seq, audit_id, chain_seq }` after each commit: what the standby's copy holds. A
  standby that acknowledges nothing for 60 s while data waits for it is detached (the connection ends; it may dial again). The hub's
  audit says `standby.refused[code=…]` and `standby.detached`, at most once an hour per machine and action, never each batch.
- **Off the hub's connection.** Each conversation reads with a read-only connection of its own to the hub's database, on a thread of
  its own, in short read transactions (the snapshot is the one long read, which keeps the WAL from being checkpointed past it while it
  runs); the hub's own connection and the runtime are never held by it.
- **Nothing secret.** No message carries the hub's CA key, its token, its server key or any private key (ADR-0086 section 2): they
  are not tables of the export, and the snapshot is assembled from named tables only.

- **The standby (`agora hub standby run`).** Its copy is a hub database, `standby.db`, in `<home>/standby` (a folder only its user can
  enter), beside a `position` file (the epoch it follows and the last feed round applied; a missing one only makes the hub send a
  snapshot or a table again). It listens on nothing. Each message is applied in one transaction and checked first; one it does not
  take leaves the copy as it was and ends the conversation: events not at the next position, or whose producer and number the copy
  holds at another position; a table outside the export's list, a tail of a table that is not one, columns (names and order) that are
  not this build's, another `schema_version`, a whole table whose digest once applied is not the one sent, a part of another table
  before the last of the one being received; an `outcome` link whose row is neither at `sent` nor already at that outcome; a snapshot
  chunk out of order, or a snapshot whose size, SHA-256, integrity check, schema or group is not the one said. A snapshot is written
  beside the copy and replaces it durably (`agora_platform::rename_replace_durable`) after the copy's connection closed. It
  acknowledges after each commit, pings a hub that says nothing for 30 s and dials again after 25 s more of silence. It also pings
  when it has sent the hub nothing for 30 s while frames keep coming (a long snapshot or a table's parts, acknowledged only once
  whole), since the hub's lease counts a machine only from what it hears on this conversation (ADR-0086 Amendment E; t-6179 F2620).
- **What it takes.** Only a hub of the copy's group at the copy's epoch or later, and of the group and epoch this machine's node
  follows (its kept hub record): a welcome that names no group, another group or an older epoch is refused and the copy kept (an older
  hub with the same CA, or a hub of another installation, never feeds it). A copy that holds nothing yet takes only a snapshot. A table's parts are kept in memory up to 256 MB; a snapshot
  is taken up to 64 GB and only when it leaves a tenth of the free space (at least 1 GB) free, its size fixed by its first chunk.
- **What ends it.** A closed or silent connection, or a message the copy did not take: dial again, waiting longer each time as the node
  does. `ReplicaRefused` with the owner's withdrawal that this machine checks against its own owner devices (`DeviceTrust::owner_signer`
  and ES256 over the grant's signed bytes; this machine, the copy's group, `allowed` false) and whose serial is not below the highest
  this machine has seen (every grant and withdrawal of this machine it ever applied or took, kept per group in `grant-serial` and never
  lowered, not by a snapshot without them nor by a deletion: an old withdrawal sent again is refused): the copy is deleted (and a copy set aside), and `deleted` says `withdrawn`, the signer and the serial. That is the only
  deletion. `auth.device_revoked` (the hub sends it only for a certificate whose row reads revoked, never for one it has no row for,
  which can follow a takeover from an older copy, nor when its read failed) stops it and keeps the copy, marked `revoked` since then:
  any hub the link points to could say it to every standby, and a revoked machine's deletion cannot be relied on; the owner removes the
  copy by hand. Any other refusal (no grant in force, a withdrawal that does not verify or is replayed, another schema, the hub stepped
  down, another group, an older epoch, too much) keeps the copy and asks again in 10 minutes (one minute after `rate.limited`) and at
  the next start. Three messages the copy did not take within 10 minutes: it is set aside as `standby.db.diverged` (one kept, in the
  same folder; the older one is replaced only once the new one is moved) and made again.

### Pairing (ADR-0065)

The hub answers these messages (`schema/agora/v1/pairing.proto`, `docs/specs/pairing.md` is the design and section 12 says how the hub core
behaves); a machine sends them with `agora join` (`agora_node::pairing_client`, `docs/specs/pairing.md` section 13). All additions; nothing published changed. Capability `pairing.v1` is offered by both the hub and the node
and means "speaks these messages"; a hub that cannot pair (it does not know its certificate's hash) answers `protocol.capability_missing`. A peer that gets a pairing command it does not handle answers
`protocol.capability_missing`, as for any command it does not know.

- **Commands** (`CommandRequest` fields): `PairOpen` (94), `PairClose` (95), `PairStatus` (96), `PairApprove` (97: `pair_id`, `replace`),
  `PairDeny` (98), all from an owner window to the hub; `PairRequest` (99: `commitment`, `node_name`, `os`, `version`) and `PairReveal`
  (100: `pair_id`, `nonce_n`, `csr_pem`) from a machine, accepted only on a pairing connection (like `enroll`). `pair_id` is 16 bytes.
- **Results** (`CommandOk` fields): `PairChallenge` (23: `pair_id`, `nonce_h`), `PairResult` (24: `approved`, `cert_pem`, `ca_pem`; the
  last two are empty unless approved; `devices` (4, M7.5), the registered devices as `EnrollResponse.devices`, candidates only, set only in
  an approved result and ignored by a machine in any other), `PairStatusResult` (25: `open`, `closes_at_ms`, `pending`).
- **Standalone** (not in the command or event oneofs): `PairRequested` (`pair_id`, `kind`, `name`, `os`, `address`, `number` as six digits,
  `expires_ms`) and `PairDecided` (`pair_id`, `outcome`) are what a window renders as a card; they are memory-only state of a session and
  never events in the event store (the number is never logged). `HubAnnouncement` is the UDP discovery reply; the request is 128 raw bytes
  (`AGORA-DISCO1`) or 512 (`AGORA-DISCO2`, M7.5, whose reply also lists `addresses`, field 6, the hub's dialable certificate addresses, as hints), not a
  message; IPv6 queries go to `ff02::7446` on each interface (pairing.md section 15). `BrowserPairRequest`, `BrowserPairCreated` (the poll token is returned once, here), `BrowserPairPoll` and
  `BrowserPairState` are JSON over HTTP at `/api/pair/browser` (pairing.md section 16; A5.2 adds three optional fields: `BrowserPairRequest.device` 2, `PairRequested.device` 8 and `PairApprove.endorsement` 3, so the owner can trust the browser's device in the same press, section 16); the poll token travels in the request header `x-agora-poll` and the session, once, in the response header `x-agora-session`. A
  browser approves or denies with `PairApprove` and `PairDeny`. Enums `PairKind` (machine, browser) and `PairOutcome` (approved, denied,
  expired, closed). The hub sends the two notices to owner sessions only, on the events stream, as frame kinds `PAIR_REQUESTED` (5) and
  `PAIR_DECIDED` (6) (`agora_protocol::frame::kinds`), memory only; other clients never receive them and clients ignore kinds they do not know.
  Kind 7 on the same stream is ADR-0161's `AGENT_ACTIVITY`, memory only too ("An agent's activity line"); kind 8 is ADR-0166's `AGENT_SELF_UPDATE_OUTPUT`, memory only and the owner's only ("Running an agent's own updater from the window"); kind 9 is ADR-0171's `REPO_CLONE_PROGRESS`, memory only and to the session that asked for the clone only ("A new folder or a clone from the Start an agent dialog").
- **Errors**: `pair.closed`, `pair.limit` (`seconds`), `pair.expired`, `pair.mismatch`, `pair.denied`, `pair.unknown`, `pair.state`
  (`state`), `pair.insecure_transport`, `pair.names_missing` (`reason`, `names`; the hub refuses `PairOpen` when it cannot name its addresses in its certificate), and the machine-local, never-sent `pair.name_unverified` (`name`), `pair.discovery_unconfirmed` and `pair.ca_mismatch`; see `error-codes.md`.

### Preview (ADR-0088)

`schema/agora/v1/preview.proto`, `docs/specs/preview.md` is the design. A node answers `PreviewOpen`, `PreviewClose` and `PreviewList`,
records `PreviewChanged`, and relays `PreviewConnect` on its control socket and through its hub link (build step 2,
`crates/agora-node/src/preview.rs`, `preview_relay.rs`, `uplink_client.rs`); the hub (step 3, ADR-0088 Amendment A) offers
`preview.v1`, routes a window's `PreviewOpen`, `PreviewClose` and `PreviewList`, and opens the connections itself from its preview
origins (`docs/specs/preview.md`, "The hub's part"); a window's own `PreviewConnect` stays refused. `PreviewChanged` goes to the person
whose device opened the forward (one opened on the node's control socket, to the owner) and `PreviewSuggested` to the owner.
All additions; nothing published changed. Capability `preview.v1`: the node offers it in its `Hello` (from 0.3.42); the hub relay
(step 3) adds it to the hub's list, and a hub never sends a preview command to a node that did
not offer it. **Older peers refuse, they do not drop:** until then every peer answers `protocol.capability_missing`. The hub answers
`PreviewConnect` with `capability` = `preview.v1`; a node that does not handle a preview command answers, as for any command it does
not know, with `capability` = the command's name (`preview.open`, `preview.close`, `preview.list`, `preview.connect`). A client treats
either as "previews are not available here" and never assumes an open worked from silence.

- **Commands** (`CommandRequest` fields): `PreviewOpen` (102: `port`, `expires_seconds`, `authorization`), `PreviewClose` (103: `forward_id`, `all`;
  `all` with a non-empty `forward_id`, or neither, is `protocol.invalid_message {field: forward_id}`), `PreviewList` (104) and
  `PreviewConnect` (105: `forward_id`). `PreviewConnect` is opened on a dynamic stream like `TerminalSubscribe` (any other command on a
  dynamic stream stays `protocol.invalid_message`; the hub's own check for `PreviewConnect` is the capability refusal above).
- **Results** (`CommandOk` fields): `PreviewOpenResult` (26: `forward`), `PreviewListResult` (27), `PreviewConnectResult` (28:
  `max_chunk_bytes`, `window_bytes`, `rate_bytes_per_second`, `total_bytes_limit`); `PreviewClose` answers `empty`. A forward is a
  `PreviewForward { forward_id, port, opened_at_ms, expires_at_ms, creator, state, close_reason }`.
- **`PreviewSuggestionGone`** (`Event` 148, capability `preview.suggest_gone.v1`: `agent_id`, `port`; ADR-0088 Amendment B, t-11655): the node
  withdraws a suggestion it made itself when the port stopped listening (once; never for one an agent raised with `preview_suggest`). A
  window removes the card for that machine and port; one that is not known changes nothing. The hub relays it where it relays
  `PreviewSuggested`: to the owner and to the person who started that agent. The node offers the capability and the hub agrees it; a
  hub that did not agree gets the event without its body (`gated_events`), so an older hub never refuses it.
- **Events** (`Event` fields): `PreviewSuggested` (80: `agent_id`, `port`, `note`) is a fact "my app is on port N". It is shown as a
  card with an Open button and is never an open and never carries authority; the note is untrusted text. `PreviewChanged` (81: a
  `PreviewForward`) is written when a forward opens or ends, for the indicator and the audit trail (the port, never the content).
- **Stream frames** (dynamic stream opened by `PreviewConnect`, one stream per TCP connection to the forward's port; the hub relays
  frames without decoding them, like the terminal relay). Kinds 20..22 are new and do not reuse 0..3 (terminal) or 10..11 (chat):

  | Kind | Name | Payload | Direction |
  | --- | --- | --- | --- |
  | 20 | `PREVIEW_DATA` | raw bytes, at most `max_chunk_bytes` (default 16384) | both |
  | 21 | `PREVIEW_CREDIT` | `PreviewCredit { bytes }` | both |
  | 22 | `PREVIEW_END` | `PreviewEnd { reason, bytes_to_target, bytes_from_target }` | either, once, before kind 255 |
  | 255 | `STREAM_CLOSE` | empty | either (as for every dynamic stream) |

  Each side starts with `window_bytes` (default 262144) of credit toward the other and sends no `PREVIEW_DATA` beyond the credit it
  holds; the receiver grants more with `PREVIEW_CREDIT` as it drains. A frame over `max_chunk_bytes`, or data beyond the credit, ends the
  stream with reason `PROTOCOL`. `rate_bytes_per_second` and `total_bytes_limit` (0 = none) are ceilings the node enforces; going over
  ends the stream with reason `BUDGET`. So does a connection over the node's connection caps (32 at a time per forward, 64 for the node):
its `PreviewConnect` is still answered `ok`, and the stream ends at once with `BUDGET` and no bytes either way, so `BUDGET` also means
"over the connection budget" (the maintainer's choice, 2026-11-27, instead of a new error code). A side that receives `PREVIEW_END`
or `STREAM_CLOSE` from the other says nothing back; there is no half-close (an end ends both directions). Frames the other side had
already sent may still arrive after a side ended a stream; it drops them. Nothing of a connection is sent after its own `PREVIEW_END`,
and once the next `PreviewConnect` on the same stream is answered, nothing of the old connection follows (the node seals it first); a
stream whose connection the client has not ended takes no second `PreviewConnect` (`protocol.invalid_message {field: stream_id}`). The node writes every byte
it read from the program before it says `TARGET_GONE`, and the `PREVIEW_END` counters are the bytes relayed each way. The node never
reads or changes the bytes (`Host`, `Origin` and every header reach the program as sent). On the node's hub link each preview connection runs on a local connection
of its own, and its frames to the hub wait in one small queue (16 frames) that is sent only while no answer and no terminal frame
waits; each frame is tied to its connection, so after the hub closes a stream nothing of that connection is sent on it again. Preview
frames are the lowest priority (section 6): they never delay terminal bytes, and input
  outranks them. `PreviewCloseReason`: `CLOSED`, `EXPIRED`, `NODE_STOPPED`, `TARGET_GONE`, `BUDGET`, `PROTOCOL`, `POLICY`. Constants:
  `agora_protocol::frame::kinds::{PREVIEW_DATA, PREVIEW_CREDIT, PREVIEW_END}`.
- **Signing: `preview-action-v1`.** Through the hub a `PreviewOpen` carries a `PreviewAuthorization { device_id, nonce, expires_at_ms,
  signature }` (the shape of `DirectoryAuthorization`, defined in `preview.proto` because `commands.proto` imports it), signed by a
  device the node trusts (ADR-0020) over the domain, one NUL byte, and then every field length-prefixed, in the order the approval card
  shows them (the node, the port, how long) and the request carries them:

  ```
  preview-action-v1 0x00 F(node) F("open") F(port) F(expires_seconds) F(nonce) F(expires_at_ms)
  ```

  `F(x)` is the decimal byte length of `x`, `:`, then `x` (UTF-8, concatenated with no separator), as in the device messages and the
  ADR-0059 `signed_list`. Numbers are rendered canonically: decimal digits, no leading zeros, no `+`, no whitespace, `0` as `0`
  (`expires_seconds` is what the request carries, `0` for the default, so the signature covers exactly what was shown). The node and the
  nonce may contain any byte, a NUL included; the prefixes mean no two different tuples sign the same bytes. The node verifies, never the
  hub: the device is trusted there (ADR-0020), the signature verifies, `expires_at_ms` is in the future and at most 5 minutes ahead of
  the node's clock, and the nonce has not been seen. A nonce is single-use and the node keeps it until the signature's expiry
  (persisted, so a restart does not forget it). A signature made for another node, port or lifetime, or by another device, does not
  verify, so the hub can neither open a forward nor change its port or lifetime. An agent cannot send `PreviewOpen`; a suggestion is only
  an event. `PreviewClose` and `PreviewList` need no signature (closing only removes access; listing shows ports and creators to people
  who may see the machine). On the node's own control socket (the owner) no signature is needed. Vectors:
  `schema/fixtures/signing/preview-action-v1.json` (`crates/agora-protocol/tests/preview_signing.rs`, which also checks that fields holding
  NUL bytes cannot be shifted between the node and the nonce).
- **Errors**: `preview.port_refused` (`port`, `reason`), `preview.limit` (`limit`), `preview.expired` (`forward_id`),
  `preview.unknown` (`forward_id`), `preview.unavailable` (`reason`); see `error-codes.md`.

### Opening addresses and browsers on a machine (ADR-0196)

`schema/agora/v1/open_url.proto`, [ADR-0196](../adr/0196-a-link-from-a-remote-terminal-opens-where-the-person-is.md) is the design.
Named in the schema step (t-11156). The node offers `open_url.v1` from step 3a (t-11341), and the hub agrees on it from t-11425. All additions;
nothing published changed.

- **The node (step 3a).** `agora open-url ADDRESS` sends one line, `agora/open_url {token, url}`, on the agent's own socket
  (`AGORA_OPEN_URL_SOCKET`, with the run's `AGORA_OPEN_URL_TOKEN`), the first line of a connection of its own, answered
  `{"offered": true}` and closed. The node checks the process that connected is the agent's or below it (T80) and the token is the
  run's, then reads its policy: `links.open_in = window` (the default) offers, `here` refuses (`disabled`) and the machine opens links
  as before. With `auto`, the policy chooses `window` only when the node sees no graphical session. An unknown value or an
  unreadable policy file means `here`. Then it reads the address strictly (http/https,
  printable ASCII with no `\`, no user or password, at most 2 KiB, a host of letters, digits, `-` and `.` or a bracketed IPv6
  address, and a host ending in a number only as a dotted IPv4 address), and keeps the offer in memory: 10 minutes, at most 3 a
  minute and 5 waiting per agent (a sixth drops the oldest), and an equal address renews its offer. A refusal is `open_url.refused`
  with its `reason`; `agora open-url` says it and exits 1. `open_url.v1` is offered at each dial while the policy selects `window`. A
  take's answer is never kept for its idempotency key.
- **The agent's launcher (step 3b, t-11342).** At startup the node prepares a `BROWSER` launcher when its policy selects `window`.
  It gives each new terminal agent with a mesh socket the launcher and, on Linux and macOS, the opener shims described in ADR-0196.
  Each such run receives a separate open-only pair. A host may leave it for its tools while stripping its reporting pair.
  For compatibility, the CLI uses `AGORA_AGENT_SOCKET` and `AGORA_REPORT_TOKEN` only if both open-only variables are absent.
  The node still accepts the run's reporting token for opens. Only `agora/open_url` accepts the open-only token. Reports,
  stands and host requests still require their own permissions. The helpers pass addresses as arguments and never store tokens.
- **The hub and the window (t-11425).** The hub agrees on `open_url.v1`, relays each `OpenUrlOffered` to the agent's owner and the
  person who started it, and sends the unscoped owner's `OpenUrlTake` to a machine that agreed on it (`protocol.capability_missing`
  otherwise, never sent). It keeps no offer and never logs or audits a take's answer (its audit row names the action alone). The
  window keeps the live offers (`expires_at_ms`, a renewal replacing its offer) and says the agent's newest in one line of its pane,
  its full-size view and the phone's agent screen: "<agent> wants to open <host/path>" and how many more. Open takes the offer and
  opens the answer in a new tab with no opener, only when it is `http(s)` on the offer's own scheme, host and port; an opened offer
  leaves the line. A loopback offer says Preview instead and is a card in the Preview pane. Both the node and the
  window treat localhost names, loopback and unspecified addresses, including their IPv4-mapped IPv6 forms, as local.
  The window also checks the returned host before opening a tab. Dismiss is window-local.

- **`OpenUrlOffered`** (`Event` 143, capability `open_url.v1`): a program in an agent's process tree asked to open an `http` or
  `https` address (`agora open-url`, the `BROWSER` launcher, or the `xdg-open` and `open` shims). The fields are `agent_id`,
  `offer_id`, `scheme`, `host` (the browser's reading), `port`, `path` (at most 120 characters, never the query or fragment),
  `loopback`, `callback_port` (a loopback `redirect_uri`, `redirect_url` or `callback` parameter's port, read after one
  percent-decode; 0 when there is none or it does not parse) and `expires_at_ms` (at most 10 minutes on). The full address stays in
  the node's memory: never in this event, the event store, an audit row or a log line. A repeated address renews its offer under the
  same `offer_id`. The hub sends it, as `PreviewSuggested`, to the owner and to the person who started the agent.
- **`OpenUrlTake`** (`CommandRequest` 234: `agent_id`, `offer_id`; to the agent's machine, only one that agreed `open_url.v1`),
  answered by **`OpenUrlTaken`** (`CommandOk` 112: `url`, the full address). The node refuses an offer that expired or is another
  agent's. Not signed: it opens nothing on the machine. The window opens the address on the person's own computer, or through Preview
  for a loopback one. The hub relays the answer and never logs or stores it. Until the hub step checks the person who started the
  agent, the hub takes it from the unscoped owner only.
- **`BrowserSeen`** (`Event` 144, capability `browser.seen.v1`: `agent_id`, `browser_id`, `kind`
  `BROWSER_KIND_CHROMIUM`/`FIREFOX`/`WEBKIT`, `headed`, `devtools_port`, 0 when none or not yet seen to listen, `allow_origins`: the value of its `--remote-allow-origins`, empty when the flag is absent, as an older node says; a browser refuses a DevTools WebSocket whose `Origin` is not on it, so a window offers View only for a Chromium browser with a DevTools port and `*` as a whole item in the list) and **`BrowserGone`** (`Event` 145: `agent_id`,
  `browser_id`): a browser's root process appeared in an agent's tree, and ended. The node tells it from the program's name and
  arguments only, never its environment. These events reach the same people as an offer. A receiver replaces
  what it holds by `browser_id`. To a hub without `browser.seen.kept.v1` the node says each browser still running again every 5 minutes
  (a stored event each time: 288 a day for one browser, at most 4 per agent); a hub with it keeps them (*Browsers in the snapshot*, below).
  **View** opens the page served by the browser's own listener. The forward carries the preview's origin, including a port
  assigned when Preview opens, or the desktop app's local mirror origin. A browser launched earlier cannot predict that port.
  The window never suggests widening the list. A wildcard lets any page the person visits drive that browser.
- **`BrowserClose`** (`CommandRequest` 235: `agent_id`, `browser_id`; only to a node that agreed `browser.seen.v1`), answered by an
  empty `CommandOk`. The node ends that browser's process tree after checking it is still in that agent's tree with the same start
  time. It never stops the agent. The person's action: the hub never sends one on its own, and until the hub step it takes the
  command from the unscoped owner only. A browser that is gone, is not the process it was said as, or is no longer in the agent's tree
  is `browser.gone`. A node offers `browser.seen.v1` where it can read a process's arguments (Linux, macOS and Windows).

### Certificate renewal (ADR-0085)

All additions; nothing published changed. A machine renews its client certificate itself, over a connection it opens with the certificate
it has, so no code and no owner step is needed while it is still valid.

- **Messages** (`schema/agora/v1/enroll.proto`): `RenewRequest { csr_pem }` and `RenewResponse { cert_pem, not_after_ms }`. `CommandRequest`
  field 108 (`renew`) and `CommandOk` field 30 (`renew`) carry them. Golden fixtures: `RenewRequest` and `RenewResponse` in
  `schema/fixtures/v1/`, the two oneof arms in `schema/fixtures/enroll-renew/`.
- **Capability `enroll.renew`.** Offered by a hub that handles the command (the hub offers it from step 1). A node offers it too, from step 2 (ADR-0085), so that the hub's `Welcome` says whether the hub handles it: the intersection contains `enroll.renew` only when both do, and a node asks only then (an older hub never sees
  the message). A node offering it means "I understand renewal"; it is not a message the hub sends to a node.
- **Where it is accepted.** Only as the first command (`STREAM_COMMANDS`, kind 0) on a TLS connection whose client certificate verifies and
  that the hub lists as active (the connection of ADR-0061's one-shot questions). It is answered once and the connection ends. Without a
  certificate it is `auth.unauthenticated`; from a client it is `protocol.invalid_message`.
- **What the hub does.** The CSR comes from the machine, which makes a fresh key pair each time. The hub issues a certificate for the same
  node id as the connection's certificate, for client authentication only; any name, extension or usage in the CSR is ignored, exactly as at
  enrollment. It records the new serial and an audit row (action `enroll.renew`, node, outcome `ok serial=NEW presented=OLD`), and does not revoke the previous certificate:
  that stays valid until its own end, and the hub revokes a machine's older serials 7 days after the machine first connects with a newer one.
- **Only the newest certificate renews.** A machine's older certificate that is still valid (its grace) may connect but not renew: a copy of
  an old certificate and key could otherwise renew hourly, become the newest, and have the real machine's certificate revoked a week later.
  The hour limit is checked after that, so a copy of an older certificate cannot use up the real machine's hour.
- **Lost answer: an idempotent re-issue.** The hub keeps, for each certificate a renewal issued, its PEM (public data) and the SHA-256 of
  the public key of the request it was issued for (`devices.cert_pem`, `devices.csr_key_hash`, part of schema 13). When a machine presents
  a certificate that is not the newest and sends a `RenewRequest` whose request carries EXACTLY that public key, while the newest
  certificate was issued by a renewal and has never connected (`first_seen_ms` empty), the hub answers with that same certificate again:
  same serial, nothing issued, nothing revoked, no new certificate row, only an audit row `enroll.renew_resent` (`presented=OLD serial=NEW`).
  Resends are outside the hour limit for new certificates and limited to 5 an hour per machine (`too_frequent` after that). This gives a
  thief nothing: the private key of the request never left the machine, so someone holding only an older certificate cannot send that key,
  and any other request from an older certificate is `superseded`. Only the newest issued certificate is resent, and not after it has
  connected. **The node must keep the fresh key and the request of a renewal until it has received and stored the answer** (the next
  step's requirement), and send the same request again after a failure.
- **Refusals** are `enroll.renew_refused` with a `reason`, checked in this order: `unknown`, `revoked`, `expired` (the end the certificate
  carries has passed), `too_old` (the hub's record says it issued the certificate more than one current lifetime ago; it differs from
  `expired` when the certificate carries a later end than the hub's lifetime now allows, for example after the lifetime was lowered),
  `superseded` (a newer certificate of the machine exists), `too_frequent` (a certificate was issued for this machine within the last hour;
  not for the machine's newest certificate when it is of the CA before a takeover, ADR-0086 step 3: the hour counts the hub before's
  certificates, and the machine needs one of this hub's CA, once, since the new one is then its newest; a certificate the hub before
  dated after this hub's clock is held to the hour, since the new one would not be the newest, t-3657). A CSR that does not parse is
  `protocol.invalid_message` (`field` `csr_pem`).
- **Grace and limits.** `devices` records when each certificate was issued and when the machine first connected with it
  (`first_seen_ms`, schema 13). A machine's older certificates are revoked 7 days after that first connection with a newer one (checked at
  each connection and daily); an open connection on a revoked one is closed by the usual check. One certificate per machine per hour counts
  every certificate issued for it, enrollment included.
- **Refusals are audited** as `enroll.renew_refused` (node, outcome `reason=R presented=SERIAL`), at most one row per machine per reason per
  hour, so a flood cannot grow the table. `superseded` and `too_frequent` are the signal that someone holds a copy of a machine's certificate
  : the owner sees them in the audit view; a thief with the machine's CURRENT certificate
  and key is indistinguishable from the machine until the owner notices, and revocation (ADR-0015, ADR-0073) is the answer. A machine that
  lost the answer of a renewal asks again with the same request and is answered again (see Lost answer).
- **Clock.** The grace and the hour limit use the hub's clock. A clock that jumps forward can revoke a machine's older certificates early
  (only ones a newer certificate already replaced and that has connected); one that jumps back only delays it.
- **The node side (step 2, `agora-node` `link_renewal` and `cert_renew`).** A node looks at its certificate at start and then hourly. When
  a third of the certificate's own life is left (computed from its `notBefore` and `notAfter`; 30 of 90 days) and the hub's welcome listed
  `enroll.renew`, it makes a fresh key and request, **writes both to `<link dir>/renew-pending.pem` (private, whole-file replace) before it
  sends anything**, and sends the request over a one-shot certificate connection made with its current certificate. It keeps the file until the
  answer is stored; after a crash or a lost answer the next start sends the SAME request (the hub answers it again with the same
  certificate). An answer is used only when it chains to the pinned CA, has not ended and has started or starts within 24 hours of the node's
  clock (ADR-0085 Amendment A: a clock behind the hub's still renews; the chain is checked at the certificate's own start; pairing keeps
  "valid now" with 10 minutes of slack), lasts at most a year, is for client authentication only and not a CA, names this node, carries the
  public key of the request and of the persisted key, and ends later than the certificate in use; otherwise it is dropped, the pair in use
  is kept, and the same request is asked again after an hour. Five answers in a row rejected for `node`, `key`, `usage` or `chain` give the
  request up (its key goes with it, and the next due look makes a new one); answers rejected for `validity` (time) or `not_newer` never do,
  because only the pending key can take the certificate the hub has already issued, and a new request would be answered `superseded`.
  `agora doctor` says a `validity` rejection may be this machine's clock. A good answer is stored in this
  order: the pair in use to `previous.pem`, then `cert.pem`, then `key.pem`, then `renew-pending.pem` removed; a start that finds the
  certificate and key as two halves finishes the install from the pending file, or, when the key cannot be written, rolls back to
  `previous.pem` (only for the same node id as `node-id`; a link save removes `previous.pem`, `renew-pending.pem` and `renew-state` first);
  when nothing can be written the node still dials with a certificate and key that match (the previous pair, or the new certificate with the
  pending key from memory), never with two that do not. A pending request is bound to the fingerprint of the certificate it was made for
  and dropped when that is not the certificate in use. Leftover `<file>.tmp-<digits>` files of the folder's writers are removed at each load. The uplink reads the pair before
  each dial, so the next connection uses the new one, and `previous.pem` is removed once a connection made with the new certificate was
  accepted. Refusals are never final, because a hub can be at fault (a database restored from a backup answers `unknown` or `superseded`,
  a wrong clock `expired` or `too_old`): `unknown`, `revoked`, `expired` and `too_old` are remembered (`renew-state`, for `agora doctor`: the
  machine must join again, the reason and when the hub was last asked) and the hub is asked again about once a day (a tenth more at random,
  a fresh request each time); `superseded` is the same and logged as security relevant; a success clears the state. `too_frequent` waits
  an hour. An answer that does not check out is asked for again after an hour, five times in a row, then the request is given up and a new one
  is made after a day. A hub that cannot be reached or answers anything else is tried again with a growing wait (a minute, doubling, at most an
  hour) and logged once per change; a hub that welcomed the node without `enroll.renew` is asked about once an hour, logged once, and `agora
  doctor` says it does not support renewal yet. Text from the hub that is kept, logged or shown is cut to 200 characters without control
  characters, and a state file that cannot be read is ignored. Whether the certificate has ended is worked out from the clock at every look
  and never written down (a clock that jumps forward and back must not leave a verdict behind); a certificate that has ended is not asked
  about: only a new join helps.
  A revoked or unknown certificate is refused at the TLS connection before any command, so the node sees a failed connection, not the reason.
- **The hub's own certificate** is not a message: once at start and then daily the hub replaces its server certificate when fewer than 30 days
  remain (same names, same CA, a fresh key), rewrites `<hub dir>/server-cert.pem`, and new connections use the new one while open ones keep
  theirs (nodes pin the CA, not the certificate). The new certificate is switched on first; when `server-cert.pem` cannot be written afterwards the hub logs a warning and counts it, and keeps
  serving the new one. A failed round (or a panic) is logged at warn level and retried after 5 minutes, doubling up to an hour. A pairing
  session in flight keeps working across a swap: it froze the hash of the certificate its own connection was shown, and that connection keeps
  its own certificate; the hub's current hash is refreshed for later ones.

### A structured agent's conversation (ADR-0090)

All additions; nothing published changed. **Built (steps 3 and 4 of the ADR):** the ACP bridge and the node send and handle everything
below and advertise the four capabilities. The hub relays and gates them and keeps the last of each per agent (step 5); the clients (steps 6 and 7) are built after. A node that lacks a capability refuses `AgentSetConfig` and `AgentCancelTurn` with `protocol.capability_missing`, and the hub never
forwards either to a node that did not offer it.

- **Chat entries** (`ChatEntry`, `schema/agora/v1/commands.proto`). New `ChatKind` values `CHAT_KIND_THOUGHT` (6, the agent's thinking in
  `text`) and `CHAT_KIND_PERMISSION` (7, a marker). New fields: `call_id` (9), `tool_kind` (10, `ToolKind`, the ACP names), `status` (11,
  `ToolStatus`), `paths` (12, `ToolLocation { path, line }`), `output` (13) and `output_truncated` (14), `started_ms` (15) and `ended_ms`
  (16, node clock; the duration is their difference, `ended_ms` is 0 while the call runs), `plan_steps` (17, `PlanStep { text, status,
  priority }`), `queued` (18, a user entry waiting behind a turn), `approval_id` (19) and `permission_outcome` (20, `PermissionOutcome`).
  `text` keeps its old meaning for every kind (tool name and arguments as JSON; plan lines joined by `"\n"`), so an old client still reads a
  complete conversation. Unknown kinds and enum values read as `UNSPECIFIED`.
- **An entry changes in place.** A tool call and a plan are ONE entry whose later versions carry the same `entry_id`. A client that knows the
  node's capability `chat.rich` replaces the entry it holds; a client without it ignores the repeat (ADR-0038) and keeps the first version.
  The existing fixtures are not touched: the new fields have fixtures of their own in `schema/fixtures/chat-rich/`.
- **Events.** `AgentSessionConfig` (`Event` field 39: `agent_id`, `options[]` of `SessionConfigOption { id, name, description, category,
  type, current, choices[], skips_permissions }`; replaces the previous report; the reasoning effort is the option with category
  `SESSION_CONFIG_CATEGORY_THOUGHT_LEVEL`) and `AgentCommands` (`Event` field 66: `agent_id`, `commands[]` of `AgentCommand { name,
  description, input_hint }`; replaces the previous list). The hub stores and relays both and keeps the LAST of each per agent in its view (at most 64 KiB encoded, 64 options of 64 choices, 100 commands: a larger report is not kept and the one before it is dropped; gone when the agent exits, is interrupted or is forgotten). `AgentSnapshot` has no field for them (adding one needs a schema change), so a window that takes a snapshot is sent each kept report right after it, as the event the node sent, at the snapshot's `pos`; a window applies these two events, which only replace, although their position is not after its own. A window that resumes from a position gets them from the backlog as before. Only for agents the window may see.
- **Commands.** `AgentSetConfig` (request field 106: `agent_id`, `config_id`, `value`; capability `agent.set_config`) and `AgentCancelTurn`
  (107: `agent_id`, `drop_queue`; capability `agent.cancel_turn`), both the user's own and unsigned. Distinct from `AgentStop`: cancelling
  a turn ends no process. The hub audits and scopes them like `AgentSetModel`. With `drop_queue` what waits when the node takes the command is thrown
  away: none of it goes out while the adapter is asked, also when the turn ends meanwhile; a prompt sent after the command waits on, and a
  cancel that fails throws nothing away.
- **Queued prompts.** `AgentPrompt` is unchanged. A node with `chat.rich` answers it for an agent without a terminal with
  `AgentPromptResult` (`CommandOk` field 29: `queued`, `queue_len`); a node without it, and every terminal agent, answers `empty`, read as
  sent. The node queues a prompt that arrives while the agent's turn is open (its adapter declared `turns`, a prompt was sent and no `idle`
  followed), at most 8 per agent (`agent.queue_full`, `limit` 8), and sends them one per `idle`, in order. A queued prompt is a user entry
  with `queued` set until it is sent, then the same entry is sent again with `queued` unset. Clarification (#908): `at_ms` is the
  node's wall-clock time of the entry's event, never adjusted; for a queued prompt that event is its send, so the unqueued version
  carries the time it was sent (the id stays: ids are never reused). A client places the person's entries by `at_ms`, ties and
  out-of-order times broken by entry id, each just before the first other entry that is not older, and draws a prompt still waiting
  after everything; a client that saw the entry become unqueued may place it after the newest agent entry it held at that moment
  (times can tie within a millisecond). Otherwise two turns' answers read as one reply (RM-44). A tool call that is `pending` or
  `in_progress` when its turn is over will not finish; ACP has no cancelled status and leaves marking such calls to the client, so the
  window shows them as stopped once a later prompt was sent, or once the agent has been `idle` or finished for a moment (not while
  `unknown`), and the node sends no invented status. Prompts that will not be sent (the adapter
  ended, or `AgentCancelTurn` with `drop_queue`, or its send failed) leave the transcript and a notice `adapter.queue_dropped` (`count`,
  and since #908 `entries`: the ids of exactly those entries joined by commas, so a client marks only them; a notice without it covers
  every queued entry older than it) says so: the
  schema has no way to delete an entry, so a client that holds one clears its waiting mark when it sees that notice (a tombstone entry would
  need an ADR). The queue outlives a node's restart under an agent the holder keeps (t-17018): each waiting prompt of a person's is in
  `<data>/transcripts/<agent id>.prompts.json` (the transcripts' folder and rights) before `AgentPromptResult` says `queued`, with the run
  it is for. The next node queues them again in their order, under their entry ids and before anything sent after the take-up. A prompt is
  marked there before its line is given to the adapter and leaves the queue once its send ended. Until the conversation is written,
  the file can keep the last 16 sent prompts separately for display only (t-18426). Their words return under their original entry ids
  only for the same run and only beyond the conversation's saved high id. The queue has first call on the file's 4 MiB. At either bound,
  the oldest sent words go first. If the conversation did not have them on restart, it says `chat.history_not_saved` once.
  A prompt found marked in the queue is never sent again: its
  entry stays, no longer queued, with the notice `adapter.prompt_unsure`. One the person drops leaves the file before the command is
  answered (while the file cannot be removed the command fails and drops nothing). Not kept, so dropped by a restart as before: a prompt
  that holds one of the node's secret values (or any while those cannot all be read), a task's prompt (its card goes back), any prompt of a
  node that keeps no conversation (`chat.history_max_bytes` 0), and one whose image is gone. An agent whose process ended gets none of
  them: the next node says so in its conversation (t-18269), with the same two notices and the prompts' words, also for a prompt whose
  entry was not written to the conversation's file yet. A prompt that would wait is at most 64 KiB
  (`protocol.invalid_message`, `field` `text`); one sent at once is not bounded here. The turn is an explicit state, `Idle` or
  `Busy`: a sent prompt makes it busy; the adapter's `working` or `blocked` marks the turn as running; its `idle` ends the turn only
  after that (a stray or repeated `idle` ends nothing and never sends a prompt into a running turn), or, for an adapter that never
  says `working`, once 3 s have passed since the prompt (the clock ends it when its `idle` came earlier); `done` or `unknown` ends it
  whatever came before; every turn and every restart has a generation, and a send, a cancel or a failure that comes back to another
  generation changes nothing (each queued prompt is reported once: sent, or not sent, after its send ended); the user's own entry is
  in the transcript before the prompt is sent, so a fast agent never answers ahead of it; a queued prompt whose send fails is dropped (its entry leaves with the notice) and the next one goes; and a
  turn that was cancelled and that the adapter did not end is read as over 5 s after the cancel was taken. The sends of queued prompts
  are made off the node's tick and off the supervisor's lock: no adapter that hangs stalls the tick or another agent's command.
  `AgentSetMode`, `AgentSetConfig` and `AgentCancelTurn` likewise wait for the adapter after the lock is let go.
- **A permission entry is a view, never an answer.** `ChatEntry.approval_id` of a `CHAT_KIND_PERMISSION` entry is minted by the node (the
  id of the approval it queued, ADR-0020), never taken from agent text or from an adapter item; `permission_outcome` derives only from the
  node's approval state (pending, or how the user's signed decision, a cancelled turn or the agent leaving ended it). A chat entry can never
  answer an approval: approving and denying stay `ApprovalResolve`, signed and verified on the node.
- **Size caps the node must enforce (ADR-0090 build step 4), before the hub sees anything:** `output` 16 KiB per tool call (head and tail
  kept, `output_truncated` set), 8 KiB per thought entry, 64 plan steps of 512 bytes each, 64 `paths` per tool call, 100 commands, 64 config
  options of 64 choices, at most 8 queued prompts per agent, and at most one entry update per call per 150 ms; the ring bound of ADR-0038 still
  holds. Secret removal (ADR-0080) happens before an entry exists. The schema carries no limit itself: a peer that does not enforce them is
  not conforming, and a client truncates what it shows.
- **`skips_permissions` for options** is the adapter's flag or the node's own rule (`agora_adapters::perm`, `docs/specs/adapter-protocol.md`), never the
  agent's category alone: a denylist of words that say the agent acts without asking, and, in an option about permissions (category `mode`
  or a name that says so), an allowlist of the clearly asking or read-only values: a value the rule cannot place counts as skipping, so the
  unknown case is never read as safe (the window asks the user to confirm; a node whose policy forbids skipping refuses it). Neither the
  adapter nor the node can clear the other's flag. For a select the flag is on each choice; for a boolean it is on the option and holds for
  both values in the flag, but the node judges each value: a change TO the value that keeps protection (turning `auto_approve` off,
  `ask_for_approval` on) is never refused, and where the option's words do not say which value protects, both count as risky.
  `AgentSetMode` and `AgentSetConfig` of a choice that skips follow the node's `skip_permissions`
  policy: refused with `agent.option_forbidden` (`kind`, `option`: the mode, the model or the config id, `policy` `forbid` or
  `confined_only`) when the policy does not allow it. `confined_only` asks how the agent's own process was launched (#1009, as for
  "always", ADR-0101 section 7 item 7), never the node's sandbox setting now: an agent the holder runs is not confined, also under a node
  that confines now, and one with nothing recorded counts as not confined; the same holds for `AgentSetModel` below and for an
  approved switch when it is applied. When the policy allows it, the node neither applies nor refuses the choice: it raises an
  `agent.skip_permissions` approval and answers `agent.approval_needed { approval_id }` (next item). A choice that keeps protection is
  never held to any of this. (`AgentSetModel` of a model the node judges as skipping is still refused, `agent.option_forbidden` or
  `agent.option_unconfirmed`: Amendment A covers modes and config options.) All three commands are in the team-default `signed_commands`
  of a node with limited devices. The node forgets an adapter's reported options when it restarts, so a stale list cannot decide a choice.
  What an adapter agent has in use is held to the same policy (backlog P2-16), under `forbid` and, for an agent not launched
  confined, `confined_only`: its current mode or model, or a config option's value in use, that a switch to would be refused (a select's
  choice; a boolean's value as `AgentSetConfig` judges it, so `ask_for_approval` off counts and a permission boolean whose words do not
  say which value protects counts at either value; the model by the strong words only, as `AgentSetModel`). Each report is judged as
  the adapter sent it, before the node bounds it: an id in use that is not in its own list, or not kept of it (past a cap, repeated,
  too long), is judged on the id alone (a mode id the node's rule cannot place counts as skipping). After a start, a resume or a restart
  after a crash the agent is being judged until its first reports came and were judged (by the node's tick, as every report is; nothing
  waits for them under the node's lock or in its tick): it takes no prompt meanwhile. `AgentStart`, `AgentLaunch` and `agent.resume`
  wait for that judgement, off the node's lock, up to 2 s, before they answer: one the reports refuse is answered
  `agent.option_forbidden` (`kind`, `option`: the mode, model or config option id in use, `policy`), the agent is stopped as below and
  nothing of it runs; one whose reports did not come within the wait is answered as started and stays being judged. A refusal later (after a restart, on take-up from the holder, by a report the agent makes of its own,
  for example a switch it makes itself) stops the agent as `AgentStop` would (`AgentExited`; the process is killed, not asked to
  stop), its report is not kept or passed on (no `AgentSessionOptions` / `AgentSessionConfig` carries it), no prompt queued behind its
  turn goes out (it leaves with `adapter.queue_dropped`), and its conversation gets the node's notice
  `agent.skip_permissions_refused` (params `policy`: `forbid` or `confined_only`, `setting`: `mode`, `model` or `config`; only the node
  makes it). Meanwhile no prompt reaches such an agent: `AgentPrompt` and every other prompt the node sends (a task given to it, a
  helper's first prompt) are refused with `agent.option_forbidden`, and with `adapter.no_answer` (call `session`, `waited_ms` 2000) while
  the first reports after a launch have not come; a prompt already under way when the node stops the agent is answered
  `agent.option_forbidden`. Under `allow` such an agent runs, shown as acting without asking.
- **A running agent switched to a mode or option that skips permission questions (ADR-0090 Amendment A).** Raised by the node, from a
  window's `AgentSetMode` or `AgentSetConfig` only (an agent, the mesh and the hub have no path to it); no schema message is new:
  - `ApprovalRequested { action: "agent.skip_permissions", agent_id, detail, expires_at_ms }`, expiring after 10 minutes like every
    request. `detail` is the node's own rendering, a JSON object: `node`, `agent` (the agent id), `agent_kind`, `folder` (the agent's
    folder on that machine), `option_type` (`mode` or `config`), `option` (for a mode the literal `mode`, otherwise the config id),
    `option_name` (the agent's own name for the option, untrusted, at most 64 characters, `""` for a mode), `value` (the mode id or the
    value chosen), `value_name` (the agent's own name for it, untrusted, same bounds), `skips` (always `true`: the node's own judgement
    that the choice makes the agent act without asking, never the agent's word) and `scope` (`session`: the choice lasts until the
    agent ends, restarts or is switched back). Every string that came from the agent or the machine is shown without control and
    format characters (Cc, Cf: bidirectional controls, zero-width characters, the byte order mark, line and paragraph separators);
    `agent_kind` is cut at 64 characters, `folder` at 256, the two names at 64, a cut marked by a final `…` inside the bound. `option` and
    `value` are never altered (they are signed as shown): a choice whose option id or value is empty, longer than 128 bytes or holds such a
    character gets no card and the command is answered `agent.option_unknown`. A window writes its own words from these fields (UI vocabulary, ADR-0024) and shows the
    ids `option` and `value` beside the agent's names, which are text a model chose.
  - The command is answered with the error `agent.approval_needed { approval_id }`; the choice is not applied. A repeat of the same
    command while that request waits gets the same id (one card per agent, option and value); a command naming another value of the same
    option withdraws the waiting card and raises a new one.
  - The decision is the existing `ApprovalResolve { approval_id, approved, signer_device_id, signature }` (`helper_grant` 0 and
    `helpers_may_start` false: anything else is refused), signed over the domain `agora-approval-skip-v1`, one NUL byte, then
    `F(node_id) F(approval_id) F(verdict) F(agent_id) F(option_id) F(value) F(sha256(detail))`, concatenated with no separator, where
    `F(x)` is the decimal byte length of `x`, `:`, then `x`; `verdict` is `1` or `0`; `agent_id`, `option_id` and `value` are the
    detail's `agent`, `option` and `value`; the hash is SHA-256 of `detail` exactly as announced, lowercase hex. Lengths are
    canonical decimal (no leading zeros, no sign); the fields are raw bytes (UTF-8 as given, no normalisation). Vectors:
    `schema/fixtures/signing/approval-skip-v1.json` (checked in `crates/agora-protocol/tests/approval_skip_signing.rs` and by the node).
  - The node verifies the signature against `trusted-devices` as for any approval (an untrusted device or a signature over other bytes is
    `approval.signature_invalid`), the id is single use (a replay is `protocol.invalid_message`, `field: approval_id`) and a late
    decision is `approval.expired`. Only an `approved` verdict applies anything, and it applies exactly the option and value the node
    rendered and stored when it raised the request, never anything in the decision. A denial, an expiry and a withdrawal change nothing.
  - Scope is the agent's session: the waiting request is withdrawn (announced as `ApprovalResolved { approved: false }` with no signer)
    when the agent ends, is stopped or its adapter crashes, when the option is set to any value by another command, and when it
    is superseded; an approval decided after the adapter restarted applies nothing and is answered `agent.not_found` (the run it named is gone, and the node's
    own check of what the agent offers fails). A node restart forgets every waiting request and every approval: the agent that comes
    back asks again. At most 8 requests wait on a node and at most 6 are raised per minute (`node.resource_limit { resource:
    "skip_approvals", limit }`), and one agent may have at most 2 waiting and raise at most 3 per minute (`resource:
    "skip_approvals_agent"`), so one agent's flood never keeps another agent's card from being raised; a replacement counts as a new card
    for these limits. Policy `forbid` and `confined_only` (the agent's process not launched confined) refuse with
    `agent.option_forbidden` before any request exists, and again when an approval arrives for an agent no longer launched confined. Switching back to a value that keeps protection needs no approval.
  - An adapter can never raise this card or any other node-made one: an approval request from an adapter whose action is in the `agent.`
    namespace (`agent.start`, `agent.skip_permissions`, ...) gets no card, consumes nothing and is answered "denied" at once.
  - Node capability `approval.skip_permissions`, advertised only by a node that handles the above and passed by the hub. A client that
    sees `agent.approval_needed` shows the card of the `ApprovalRequested` it already receives; against a node without the capability
    the command is still refused with `agent.option_unconfirmed`.
- **Capabilities:** `chat.rich` (entries that change in place, thinking, permission entries, queued prompts, `AgentPromptResult`),
  `agent.set_config`, `agent.cancel_turn` and `agent.commands` (`AgentCommands` events), advertised by every node of this build in
  `uplink_client.rs` and passed by the hub (`hubcli.rs`).
- **What the node does with each item.** A tool call is one entry, found again by `call_id` (an id over 256 bytes is dropped, not cut); the
  first sight sets `started_ms`, the first `completed` or `failed` sets `ended_ms` (the node's clock; a status that is not final clears
  it); a field an update leaves out keeps its value. The output of a call whose paths name a secret file (ADR-0080) is not kept, and a diff
  of one keeps its path and no text; the bridge has already replaced anything that looks like a secret in output. A plan is one entry
  replaced in place while it is in the ring (a plan step is never `FAILED`; an unknown status or priority word is `UNSPECIFIED`). A
  permission entry is made by the node when its own approvals queue accepts a request; it is `PENDING` and only the node's approval
  state changes it (once: a decision is never rewritten): `APPROVED` or `DENIED` by the verified decision, `CANCELLED` when the turn was
  cancelled, the agent was stopped or ended, or the request ran out of time. `AgentCancelTurn` withdraws the permission requests of the
  agent's adapter and announces them resolved as not approved; it does not touch an `agent.start` request the agent waits for.
- **Untrusted text.** Before an entry exists the node removes from thinking, tool name, arguments and output, paths, plan steps and
  permission labels every escape sequence (CSI, OSC, DCS and the like, with their payload), every control character (C0, DEL, C1) and
  the characters that reorder text; a one-line field (name, path, step, label) also loses its line breaks. Only a bounded head and tail
  (64 KiB) of an item is looked at, and all of this is done before the transcript's lock is taken. A notice code that only the node makes
  (`adapter.queue_dropped`) is dropped when an adapter sends it. A follower that falls 1024 entries behind is dropped and TOLD: its
  stream ends with a close frame (kind 255), which the uplink relays to the hub, so the client subscribes again and gets the ring as a
  fresh snapshot instead of keeping a transcript with a hole in it. Direction marks: the override and embedding controls (U+202A to
  U+202E) are always removed; in prose (thinking, output, plan steps) LRM, RLM, ALM and balanced isolates stay, as Arabic and Hebrew
  text needs them; in names, paths, labels and arguments every direction control goes. A lone carriage return is a line break (a space
  in a one-line field); an escape sequence that is never closed (CSI, OSC, DCS, ...) swallows at most to the next line break, which stays, or 4096 characters.
- **Coalescing.** At most one version of an entry is sent per 150 ms, repeats of a final status included (the first `completed` goes at once); a version held back is stored (a new subscriber sees it) and sent by
  the node's tick once 150 ms have passed; a final tool status is never held back. A client therefore may see fewer versions than the
  agent sent, never a stale last one.
- **Cost.** One entry costs one pass over at most its cap in bytes (a length test first), one clone per follower per version and one
  binary search of the ring (at most 500 entries). Nothing is added to a terminal's byte path.
- **Errors:** `agent.option_unknown` (`id`), `agent.queue_full` (`limit`); a refusal by the agent itself is `adapter.option_refused`.

### Plan limits of subscription agents (ADR-0091)
- **`AgentQuotaObserved`** (`Event` arm 67, capability `usage.quota`): `node_id` (1, the producer's own id, checked like `NodeResources`; a
  node naming another machine is refused as forged), `tool` (2, the agent kind, `codex`), `window` (3), `used_percent` (4, 0 to 100),
  `resets_at_ms` (5), `source` (6, `file`, `statusline` for a tool's status line reporter, ADR-0091 step 4, or `command` for a command the tool offers, ADR-0091 Amendment A), `observed_at_ms` (7, the node's clock when it read a live line; for what it replays from the start of a file, the line's own time or the file's, never later than the node's clock). One observation of one plan window of a tool on a
  machine; the hub keeps the newest one per `(node_id, tool, window)`.
- **Hub table (ADR-0091 step 3):** at most 64 windows per machine (the oldest `observed_at_ms` goes, found among that machine's own windows);
  labels of 1 to 64 bytes; only for the machine that sent it. A reading replaces the stored one only when its `observed_at_ms` is not older.
  The hub cuts `observed_at_ms` back to its own clock plus 2 minutes when a session receives it (the stored event carries the cut time), so a
  node whose clock runs ahead cannot hold a window with a time in the future; the projection also never takes a time more than 2 minutes
  after the event's own `at_ms`. Clients cut a time ahead of their own clock the same way, and a client treats a missing or passed
  `resets_at_ms` as a reset.
- **Retention:** a forgotten machine's last readings stay in the table (nothing is sent for it) until the machine returns, and are
  rebuilt with the rest of the view when the hub restarts.
- **Privacy rule:** a plan limit is the use of a whole machine, not of a project. It is replayed and routed only to a window with no
  project scope (the owner's, full access). A member who was given some projects never receives it, even for a machine that hosts their
  project.
- **`window`** is `five_hour`, `seven_day`, or `minutes:<n>` (a length in minutes, `n` from 1), derived from the window's length and never
  from a field name such as "primary". A client must accept any `minutes:<n>`.
- **Bounds, by the node:** `used_percent` is clamped to 0..100; `resets_at_ms` is not more than a day in the past and not more than 31 days
  ahead of the node's clock, else the observation is not sent. An observation is sent when its numbers change, at most once per
  `(tool, window)` every 5 seconds.
- **What it never carries:** credits, balances, plan names, account ids, tokens, or any price. There is no field for them; a node forwards
  an allow-list of the four numbers and the label, and nothing else the tool wrote.
- **Fresh, reset, unknown are the client's call:** from `observed_at_ms` (its age) and `resets_at_ms` (after it passes the window is
  "reset", not the old percentage, until a new observation arrives); no observation is "unknown". A limit is never inferred.
- **Capability:** `usage.quota` is passed by the hub (`hubcli.rs`) and advertised by every node of this build (`uplink_client.rs`), which has the
  reader (manifest `[quota]`, `docs/specs/agent-manifest.md`; Codex only).
  Golden fixtures: `schema/fixtures/v1/agora.v1.AgentQuotaObserved.*` and `schema/fixtures/usage-quota/`.

### Plan limits on routes (ADR-0156 slice 1)
The messages are in `schema/agora/v1/quota.proto` (t-2154); the node's side is built (below), the hub's keeps them inert until its step.
ADR-0091's `AgentQuotaObserved` and its rules above are unchanged.
- **`QuotaGroupSet`** (`CommandRequest` arm 192) and **`QuotaGroupClear`** (193): the owner names, or ends, the quota group of one
  `(kind, account)` on the machine in `target_node`; `account` empty is that machine's default login. `group` is 1 to 64 of `[a-z0-9-]`
  (`quota_share::is_group_name`). Signed by an owner device (`signed_at_ms`, `nonce`, `signer_device_id`, `signature`); the machine
  checks the signature against its owner devices before it applies one, and a newer `signed_at_ms` replaces the word in force for that
  pair (a clear is kept as that word, so an older set cannot come back). Answer: `empty`.
- **`ProjectQuotaSettingsSet`** (194) and **`ProjectQuotaSettingsGet`** (195), answered by **`ProjectQuotaSettings`** (`CommandOk` arm 87):
  a project's `quota.share` (`share`, off by default) and `quota.routes` (`routes`: each a group name or a machine's own entry
  `<node_id>/<kind>`, sorted and without repeats). Signed like a group; the hub checks it against the owner's devices and keeps it. It is
  not sent to machines: a machine's own guard is its policy key `quota.share_to_projects`.
- **`QuotaRouteObserved`** (`Event` arm 126, capability `usage.quota_routes.v1`, offered by a node only while its
  `quota.share_to_projects` is on): `route` (1, the owner's group, empty when the reading has no owner route and always for `mixed`),
  `kind` (2), `window` (3, as in `AgentQuotaObserved`), `level` (4: `ok` below 80 %, `low` from 80 %, `critical` from 95 %, `exhausted` for
  a reading of 100 %), `percent` (5, optional, only when the owner chose the exact percent; never set in slice 1), `resets_at_ms` (6),
  `observed_at_ms` (7), `attribution` (8: `run`, `default_login` or `mixed`), `source` (9: `statusline` or `file`). The machine is the
  event's producer; there is no node field. It carries no account id or label, email, plan, credential or path.
- **The machine (`agora-node`, t-2154 step 2):** everything below only while the machine's own policy key `quota.share_to_projects` is
  on (default off); otherwise it answers the two group commands `protocol.capability_missing` (`usage.quota_routes.v1`) before any
  idempotency match, offers nothing and sends nothing.
  - **Groups** (`grants::quota_group_action`, `quota_groups.rs`): a `QuotaGroupSet` or `QuotaGroupClear` is applied only when its
    signature, over this machine's own node id, verifies against an owner device that is not limited to projects, its `signed_at_ms`
    is within 15 minutes of the machine's clock, and its nonce was not seen in that time; the newest `signed_at_ms` per `(kind,
    account)` is kept in `<data>/quota-groups.json` (written before the answer; an older word is `protocol.invalid_message`
    `signed_at_ms`; at most 256 pairs, then `node.resource_limit`). Group commands are never answered from the idempotency cache.
  - **Route rows** (`quota_routes.rs`): the machine offers `usage.quota_routes.v1` in its `Hello`, and records `QuotaRouteObserved`
    only while the connected hub's `Welcome` lists it, that connection's word ending with it; with no agreeing hub a reading is dropped,
    never queued, and a newly agreeing hub is told the last row of each route once. A reading is resolved when it is observed (ADR-0156
    note 9), never again: a status-line reading counts for the account its run was launched with (`attribution` `run`, `route` that
    account's group); a named account without a group, a run this machine did not launch, a file reading and, in slice 1, every
    default-login reading are `mixed` (ADR-0156 note 10). A group signed after the reading was observed does not apply to it. Rows are
    paced per `(route, attribution, kind, window)`, at most one every 5 seconds and only when the level or the reset time changed;
    `percent` is never set.
- **The hub (t-2809):** the four commands are the unscoped owner's (`auth.forbidden` to anyone else), and the hub offers
  `quota.share.v1` in that owner's windows' `Welcome` only.
  - **`ProjectQuotaSettingsGet` / `Set`** are answered by the hub (with a `target_node`: `protocol.invalid_message`, `field`
    `target_node`). A `project_id` that is empty, longer than 256 bytes or holds a control character is `protocol.invalid_message`
    (`project_id`). The signature is over `project_id` exactly as sent; the setting is kept under the folded id (ADR-0115), so two
    spellings of one project are one setting. A set is then refused for routes that are not
    `quota_share::routes_ok` (`routes`); for a signature that does not verify against one of the owner's devices that is not revoked,
    a nonce that is not 32 hexadecimal characters, or a `signed_at_ms` more than 15 minutes from the hub's clock
    (`approval.signature_invalid`, `approval_id`: `quota_project`); and for settings no newer than the ones in force
    (`protocol.invalid_message`, `signed_at_ms`), which also stops a replay. The settings are kept in the hub's settings (they reach a
    standby and move with an export), never sent to a machine; the answer is the settings now in force (`share` off and no routes
    when none were set). Residual: an owner word dated up to 15 minutes ahead holds back any newer word until then.
  - **`QuotaGroupSet` / `QuotaGroupClear`** go to `target_node` only when that machine agreed on `usage.quota_routes.v1`; otherwise
    `protocol.capability_missing` (`capability`: `usage.quota_routes.v1`) and nothing is sent. The machine checks the signature.
  - **Route rows:** the hub agrees on `usage.quota_routes.v1` with a node that offers it. On such a link a `QuotaRouteObserved` is
    stored whole, its `observed_at_ms` bounded by the hub's clock as for `AgentQuotaObserved` (a resend of it, the node's time unbounded,
    is held, not divergent); on any other link it is stored blank (its number used, its body never stored, shown or replicated), so
    a node that sends one never ends its session (ADR-0156 note 11). It reaches only the owner's unscoped windows (`scope`); no
    project-scoped window is ever given one. Residual, slice 1: there is no snapshot field, so a window that opens later sees a route
    only from its next reading (the node sends the last row of each route again at every agreeing `Welcome`); slice 2's project view
    is the reader.
  - **Rows the hub keeps** (t-2870, `projection/quota_routes.rs`): the view keeps the newest reading per (machine, route,
    attribution, kind, window), at most 64 per machine (the oldest goes), its time bounded by the event's own plus the skew, and never
    its `percent`. A reading outside slice 1's shape is not kept: a `mixed` or `default_login` one that names a route (note 10), a
    `run` one that names none, a route that is not a group name, or a level, attribution, source, kind or window outside their
    words. A forgotten machine's rows are hidden with it. Only the project view reads them.
  - **Group words the hub records** (t-2870, `quota_words.rs`): when a machine answers a `QuotaGroupSet` or `QuotaGroupClear` ok (a
    retry of the word it holds answers ok too), the hub records the word as the machine keeps it: one per (kind, account), the newest
    `signed_at_ms` wins, a clear stays as the word, at most 256 per machine. Kept in the hub's settings (`quota.groups.<node>`), so a
    rebuild of the view reads the same words and a standby and an export carry them. A refused, lost or timed-out answer records
    nothing; the owner's window sends the same word again and its ok is recorded then.
  - **What one project sees** (t-2870, `quota_view.rs`, read by slice 2's view and advice): nothing while its `quota.share` is off.
    Its machines are those with a folder of it or one of its running agents. A machine whose current link did not agree
    `usage.quota_routes.v1` is listed as not shared, with none of its rows, and the words the hub recorded for it decide nothing (a
    route, an agent's route, the routes allowed: the machine cannot take a recorded word back); an offline machine keeps its rows until
    they age. Routes with readings that `quota.routes` does not list are named only, never with their state. A
    reading with no route is the machine's own entry `<node>/<kind>`. Only routes in `quota.routes` are kept (empty: the groups the
    project's running agents' accounts map to under the recorded words). A group reading counts only while a recorded word on that
    machine and kind names its group, and only if it was observed at or after the newest word recorded for that machine and kind,
    taking the later of the word's signature and the hub's clock when the machine's ok was recorded (white/agent-73's rule; a reading
    names no account, so any account's change holds back every group's older readings there).
    Its state at the hub's clock: `reset` (no reset time, or it passed), `exhausted` (a 100 % reading before its reset), `aged`
    (older than one hour, or its window's length when shorter), `invalid` (a window that is not `five_hour`, `seven_day` or
    `minutes:<n>`), else `fresh`. Ready only when fresh, not exhausted and not `mixed`. No account and no percent leave it.
- **Signed bytes (`agora-quota-share-v1`):** the domain, one NUL byte, then the action and its fields, each as `F(x)` (the decimal byte
  length of the UTF-8 text, `:`, then the text):
  - group set: `F(group-set) F(node_id) F(kind) F(account) F(group) F(signed_at_ms) F(nonce)`;
  - group clear: `F(group-clear) F(node_id) F(kind) F(account) F(signed_at_ms) F(nonce)`;
  - project: `F(project) F(project_id) F(true|false) F(n) F(route_1) … F(route_n) F(signed_at_ms) F(nonce)`, `n` the number of routes.
  Numbers are canonical decimals. `node_id` is the command's `target_node`, so a signature for one machine is no use on another. Vectors:
  `schema/fixtures/signing/quota-share-v1.json` (written by a separate implementation); one place in Rust: `agora_protocol::quota_share`.
- Golden fixtures: `schema/fixtures/v1/agora.v1.{QuotaGroupSet,QuotaGroupClear,ProjectQuotaSettingsSet,ProjectQuotaSettingsGet,
  ProjectQuotaSettings,QuotaRouteObserved}.*` and `schema/fixtures/quota-routes/`.

### Plan limits a project sees, and where a task could go (ADR-0156 slice 2)

- **Messages** (`quota.proto`, t-2155): `ProjectQuotaViewGet` (`CommandRequest` 196) answered by `ProjectQuotaView` (`CommandOk` 88),
  `TaskRouteAdviceGet` (197) by `TaskRouteAdvice` (89), `QuotaGroupsGet` (198) by `QuotaGroups` (90). All three are the hub's own (no
  `target_node`). Capability `usage.quota_view.v1`, which also names the `BoardCall` tools `quota_status` and `task_route_advice` (their
  `result_json` is the same view as JSON, as `fleet_status`'s is) and a node's taking of the `quota_changed` notice.
- **Who may ask:** `ProjectQuotaViewGet` and `TaskRouteAdviceGet`, the owner or a person (member or viewer) who holds the project on
  some machine (open question 3: member windows see the same view); `QuotaGroupsGet`, the unscoped owner only, since it names the
  machines' accounts. Every other person is refused `auth.forbidden` at the hub.
- **The view** (decision 7): `share` false with nothing else while the project's `quota.share` is off; otherwise the hub's `now_ms`,
  the routes per kind as `QuotaRouteState` (a group's members combined: per window the newest reading across them, the worse one on a
  tie, then the worst window; the deciding reading named by its machine, window and times; `ready` only when fresh, not exhausted and
  not `mixed`), the machines whose key is off (`not_shared`), the routes allowed with the sharing machines where the owner could start
  their kind, and the running agents with their route and whether the asking side may give them a task (`give`: `ok` or why not). No
  account and no percent.
- **The advice** (decision 7, `route_advice.rs`): the task named on its board (`board_node_id`: the writer of a node-local board, empty
  for the shared board). Its candidates are the project's running agents and a `would start` (`agent_id` empty, `give` `owner_start`) on
  each machine the view's `would_start_on` names for an allowed route, a machine's own entry included (t-3290). Ranked, only the ready
  ones: the same checkout as the holder first, then grouped routes before coupling unknown, then `ok`, `low`, `critical`, then the
  fresher reading. Listed apart: `exhausted`, `same_group_exhausted` (the holder's exhausted group), `reset`, `unknown` (a `mixed`
  reading is never ready). Excluded: `not_shared`, `route_not_allowed` (the route named, never its state), `no_access`, `no_machine` (an
  allowed route no sharing machine of the project can start: a group none maps, or a machine's own entry whose machine is not one of
  them). The holder (`holder_agent_id`), its route's plan (`holder_plan`) and its leases with their expiry; all empty, and every `place`
  too, when nobody holds the task. `kind` and `role` asked for are matches, never filters. It moves, starts, prompts and grants nothing.
- **The board tools** (t-2155, `Hub::quota_call`): `BoardCall {tool: "quota_status", arguments_json: "{}"}` and `{tool:
  "task_route_advice", arguments_json: {"task_id", "kind"?, "role"?}}` (`role` a role word: `leader`, `developer`, `reviewer`,
  `communications`, `board_keeper`), with `project_id` the calling agent's project. Answered (`BoardResult.shared` true, the view or
  the advice as JSON in snake_case) only from a node whose link agreed `usage.quota_view.v1` and only for its agent that runs in that
  project; otherwise the tool errors `protocol.capability_missing`, `auth.forbidden` (`action`: the tool) or
  `protocol.invalid_message`. The board of a task named by its id alone is the shared board's when it holds it, else the asking
  node's own local board, never another machine's (its holders and leased paths are not the agent's to read). An agent sees the project's agents on every
  machine (as the mesh shows them) and may give none a task by itself (`give`: `no_grant`; a leader's grant is its node's, ADR-0155).
- **The notice** (decision 8): a hub `MeshPost` with `origin` `hub` and `from_agent` `quota`, which the node's broker files with the
  kind `quota_changed`. Over the hub link only the hub names `hub` as origin (it writes `origin` on every post a node sends, and no
  machine is named `hub`), and a node takes a `MeshPost` only over its hub link: its local control socket refuses one
  (`protocol.capability_missing`, `mesh.post.local`, t-3086). Like any message it is information and grants nothing. Sent by the
  hub's tick (t-2155, every minute, `Hub::quota_notice_tick`): for each project that shares its plan limits, every allowed route per
  kind (an unread one as `unknown`) goes through `quota_notices::Tracker`; a change of state, or of level while fresh, is told at
  most once per route every five minutes, a flip back inside them sends nothing, and the first look after the hub starts (or the
  project turns sharing on) only learns, so a change made while the hub was down is not told (agents see it with `quota_status`).
  It goes to the agents that hold a claimed task of the project (on the shared board or a machine's own local board) and run on that
  route, and to the project's leaders, each on a node that agreed `usage.quota_view.v1`. The body is JSON: `route`, `kind`,
  `window` (the deciding reading's), `state`, `level`, `reason`, `resets_at_ms`; no percent, no account.
- **The hub answers them** (t-2155, `hub/quota_view.rs`), with `protocol.invalid_message` for a project or task id no project or task
  has and `task.not_found` for a task its board lacks; none names a machine (`TargetNotAllowed`). Every window is offered
  `usage.quota_view.v1`. A machine shares while its current link agreed `usage.quota_routes.v1`; one not connected keeps its rows until
  they age. `would_start_on` lists the project's sharing machines (a checkout of the project or a running agent of it) whose recorded
  words map the route's kind to the group, or the machine itself for its own entry; residual: the hub does not know whether the kind is
  installed there (the machine checks at the start). `give` for a window: `ok` for the unscoped owner (ADR-0148's Give) and for a member
  on an agent of a project they hold on its machine (as their `TaskDispatch`), `no_grant` otherwise. A window limited to projects
  sees the project's plan routes on every machine (decision 2, the only widening decision 11 makes) but only the agents its snapshot
  shows (`Scope::shared_agent_visible`): another machine's agents, candidates, holder and leased paths are left out. Golden fixtures: `schema/fixtures/v1/agora.v1.{ProjectQuotaViewGet,ProjectQuotaView,QuotaRouteState,
  QuotaRouteAllowed,QuotaLiveAgent,TaskRouteAdviceGet,TaskRouteAdvice,RouteCandidate,HeldLease,QuotaGroupsGet,QuotaGroups,
  QuotaGroupWord}.*` and `schema/fixtures/quota-view/`.

### Giving a task to an agent (ADR-0095)
Schema step approved by the maintainer on 2026-11-21. Handled by every node of this build, which advertises `task.dispatch`; the hub
passes it (`hubcli.rs`). To an older node without the capability the hub refuses `TaskDispatch` with `protocol.capability_missing`.
- **`TaskDispatch`** (`CommandRequest` field 109, capability `task.dispatch`): `project_id` (1), `task_id` (2), `agent_id` (3, an agent
  of the receiving node), `by_user` (4). The node claims the open task for that agent where the project's board is (its broker; for a
  shared project the hub's board, as the agent's own `task_claim` would, ADR-0039), sends the agent one prompt built from the node's
  template around the task's title and detail (`agora_mesh::dispatch::build_prompt`: a fenced block marked untrusted task data, cleaned and
  cut to the mesh message limit), not typed over a running turn as far as the node can tell, and writes `TaskDispatched`.
  A structured agent gets it as an `AgentPrompt` would (sent now, or queued behind the turn, `agent.queue_full` past 8); one whose adapter
  took the prompt but did not answer in time keeps the task (it is likely working on it), the dispatch is recorded as `TaskDispatched`
  (`queued` false), and the command still answers the timeout error, so a retry is refused as already claimed. A terminal agent
  has no queue, and its prompt always arrives as one bracketed paste (`ESC[200~` … `ESC[201~`, then Enter), so a line break in it never
  submits part of it: a terminal program that has not turned on bracketed paste (DECSET 2004, as the node's terminal emulator sees it) is
  refused with `protocol.capability_missing` (`capability`: `terminal.bracketed_paste`) before anything is claimed; the prompt holds no ESC
  or other control character but line break and tab, so its text cannot end the paste. The agent's one slot is reserved
  before the task is claimed, so a second dispatch meanwhile is `agent.queue_full` (`limit` 1) with nothing claimed. After the claim (which
  may wait for the hub) the node looks at the agent's screen again and decides: its rules are run now on the live bottom of the buffer (never
  the user-visible viewport, and never the paced detection's last result, which a screen no rule names, such as a dialog, leaves as it was;
  a screen no rule matches is `unknown`). Between turns (idle or done, and nothing pasted into it in the last 5 seconds) it is pasted at
  once; otherwise the node holds it. A held prompt is pasted only after the same fresh look says the agent is between turns, taken right
  before the paste, for agents with a held prompt only and no more often than that agent's own detection looks at its screen
  (its pacing interval). That look is separate from detection's own, so an agent with a held prompt may have its screen read up to
  twice per interval (once by detection, once by this check) for as long as the prompt is held (at most 15 minutes). `unknown` counts as
  between turns only for a kind whose manifest has no `[[rules]]` entry with `state = "idle"` or `"done"` (it never reaches either, and
  would otherwise never get a held prompt): for such a kind the paste, and the Enter after it, may arrive while the program works or while
  it shows a dialog (an Enter can answer it). A kind that can say idle or done and is `unknown` (starting, or a screen no rule names, such
  as a startup dialog) is waited for. A prompt is held at most 15 minutes: an agent that stays busy, blocked or unknown longer gets it
  dropped and its task on the node's broker given back, so a stuck agent does not keep the task and its slot. A program that turns
  bracketed paste off after the check is refused the same way (`protocol.capability_missing`) when the prompt would be pasted at once,
  and its held prompt is dropped (logged on the machine) with the task given back. A prompt pasted at once is written on a thread of
  its own, as a held one is, and the call answers when the paste has started: the write waits until the program reads its input, and a
  terminal's input queue is small (about 1 KiB on macOS), so a program not reading at that moment never holds the call open; a paste that fails after the call answered gives the task back. A paste that
  was written but whose Enter failed means the terminal is gone (a write fails only then), so no input box keeps the text; its task is given
  back like any lost prompt.
  A prompt that never reaches the agent gives its task on the node's broker back: a held one when the agent is no longer running (stopped
  by a person or its parent, ended, crashed; checked every supervision round, so every stop path is covered), a paste that cannot start or
  fails, a queued one that the adapter refused or dropped (the adapter ended or was stopped, by a person's `AgentStop` too, or `AgentCancelTurn` with `drop_queue`; a
  queued prompt is settled only by the queue's own reports, so one reported sent keeps its claim even when the agent ends in the same
  moment). Held prompts live in
  memory: a node restart drops them and leaves their claims. For a shared project the node asks the hub's board as the agent (`task_list` with `task_id`, which answers that one task, for its text
  and status, then `task_claim`; an older hub ignores `task_id` and answers the whole board, in which the node finds the task the same
  way; a hub of this build answers a board result too big for one frame with the tool error `mesh.body_too_large` instead of sending
  it, which a dispatch passes on as its refusal; an older hub still sends it, and one over the frame limit ends that node's connection
  as an agent's own `task_list` of such a board always did)
  and still builds the prompt itself; a project known to be shared with no hub link is `board.unavailable`. A prompt that cannot be sent gives a task on the node's own broker back. Shared dispatch leaves that automatic give-back to a later step, so
  there the task stays claimed by that agent. Refusals: `mesh.recipient_unknown` (the agent is not of `project_id`, or the node has no mesh),
  `task.not_found`, `task.blocked`, `task.not_open` (also a second dispatch of a claimed task), `agent.queue_full` (`limit` 8 behind a
  structured agent's turn, 1 for a terminal agent's held dispatch), `agent.not_found` (the agent stopped while its task was being claimed or
  pasted; the task is given back), `board.unavailable` (a shared project whose hub cannot be asked), `protocol.capability_missing`
  (`capability`: `terminal.bracketed_paste`, a terminal program without bracketed paste). Not signed and not an approval: it changes no permission
  of the agent, and every sensitive action the agent later asks for still needs the person (ADR-0020). Like `AgentPrompt` it needs the
  sender's access to the agent (a viewer may not send it; a scoped window needs the project and the agent); on a node with limited
  devices it is in the team default of `signed_commands` and a grant covers it by the agent's own project (ADR-0041).
  Between a terminal agent's text and its Enter the node waits 150 ms. When someone types in that time it presses no Enter and deletes
  nothing (t-18749): the text stands in the box with what they typed, and the card is open again at once. The release says
  `DISPATCH_FAILURE_REASON_REFUSED`, so a flow's run stands at that give again; on the machine's own board so does it there, at most three
  times for a card in one run, and the leader gets one line each time; for a card a flow gave it names the agent whose box holds the text
  (t-19467). Further gives to that agent wait, and a flow passes it over, until an Enter went out, a turn began, the program started anew or its box is
  seen empty. `untyped-gives.json` keeps which agents' boxes those are (`left`: the agent and its run), so a restart of the node that keeps the terminal still knows.
  A restart of the node loses neither (t-15701): each dispatch that waits, held or in a structured agent's queue, is a row of
  `untyped-gives.json` in the data folder (the agent and its run, the task, its claim's revision, the flow; never the prompt), written
  before it waits and taken off once it is typed with its Enter, or right before it is sent. A crash in the milliseconds after that Enter
  gives back a card that did go out; one whose prompt was cut off while it was typed is given back too. The next start gives each row's
  task back at that very claim, unless the agent runs another run by then; so does a give-back that a full disk or an unreachable hub kept
  from its board (one whose card or agent the hub does not find is given up after five such answers over ten minutes). A claim the node
  still waited to hear about is such a row too, named by the digest of the give's reference and written right before the hub is asked
  (t-19468). Such a give-back is made again once a minute, a shared board's while the link is up and at once on the next one. On the
  machine's own board a flow's run stands at that give again in the same commit, so the flow gives the card once more by itself (its
  history says `not_delivered`), at most three times for a card in one run. After that the card counts as given back. Any other card there
  says it in its own history too, as `DISPATCH_FAILED` with the reason `NOT_DELIVERED` and the agent it was given to.
  On a shared board a node that starts with a prompt still queued sends `DISPATCH_FAILURE_REASON_NOT_DELIVERED` with the release
  only when the current link agreed on `task.not_delivered.v1`. The hub retries at the flow's own claim up to three times per card
  in that run (ADR-0169 Amendment I). A release already waiting for the hub keeps its original reason.
  Only a shared prompt waiting in a queue has `queued: true`. Before a held terminal paste starts, the node clears that mark
  durably. A prompt going straight to a terminal, an interrupted paste and an older row without the mark have no such proof.
  The node releases those claims without the new reason, even if it ended just before the first byte was typed.
  A conversation prompt starts without a mark. Only a prompt found in the agent's queue and put on hold gets one.
  The node clears the mark before releasing the hold. A failed write keeps the prompt on hold until a later round.
  The project's leader gets one line in its inbox about a card of the machine's own board that no flow gave. When the file cannot be read
  or written the log says so and gives go on. When a row cannot be taken off, the whole file is removed: a start before the next change
  finds none of the others either, and that change writes them anew. An older node ignores the file and leaves it: after a time on an
  older release, the next start of a newer one may give back a card whose agent was told of it by hand meanwhile, in the same run and
  under the same claim (a known limit).
- **`by_user`** is written by the hub from the window's sign-in; whatever a client puts there is replaced. The node cannot tell a command
  the hub carried from one sent on its own control socket (the uplink runs the hub's commands through that socket), so a local process
  that can open the socket can write any `by_user`. The hub's audit row of the command is the record of who asked; the event carries
  the node's copy, which is the sender's word.
- **`local_board_node_id`** (6, ADR-0095 Amendment A, t-2315): the node that writes the node-local Review board the card was shown
  from; empty is the dispatch above. Set, the task is given only from that writer's own writable local board of `project_id`, checked
  again under the board lock; a frozen, promoted or missing local board refuses it, so a card ID from before a promotion never reaches
  a shared task: the node answers `board.unavailable` (`project_id`), as it does for a writer that is not itself, and claims and sends
  nothing. Capability `task.dispatch.local_writer.v1`, offered by a node and agreed by the hub from t-2315's build step 1. The hub
  refuses a set value, before the rate counts it, to a node that did not agree on it (`protocol.capability_missing`, `capability`:
  `task.dispatch.local_writer.v1`); for a writer other than `target_node` (`protocol.invalid_message`, `field`:
  `local_board_node_id`); for an agent named with another machine (`mesh.recipient_unknown`, `to`); and with
  `replace_claim_revision` (`protocol.invalid_message`, `field`: `replace_claim_revision`). It writes no `dispatch_ref` into a bound
  dispatch (that reference is the shared board's), and a node ignores one there.
- **`TaskDispatchResult`** (`CommandOk` arm 31): `queued` (1) and `queue_len` (2) as in `AgentPromptResult`, `prompt_sha256` (3, lowercase
  hex SHA-256 of the prompt's UTF-8 bytes).
- **`TaskDispatched`** (`Event` arm 68): `project_id` (1), `task_id` (2), `agent_id` (3), `by_user` (4), `prompt_sha256` (5), `queued` (6),
  `agent_skips_permissions` (7, the agent acts without asking as the node knows it at the dispatch: a launch option that skips permissions,
  ADR-0059, or for a structured agent the mode or a config option in use that does, ADR-0058, ADR-0090 Amendment A). The prompt itself is not stored. The task's
  move is its own `TaskChanged` as before. Names no machine (the agent is the producer's); a window sees it when it may see the agent.
  A flow's give on a node's own board names `flow:<name>` in `by_user` (ADR-0169, `docs/specs/flows.md`).
- **Limits:** at most 8 tries per minute per person, counted by the hub across all that person's windows and connections, every try that
  passed the access check, also one the node then refuses (`task.dispatch_limited`, `limit`); one dispatch per task at a time follows from
  the claim. The owner's `TaskTransfer` of the shared board counts against the same limit (M1.5 audit, T58): it is a task given to an agent, and each one makes the hub send the target's node a probe and a replacing dispatch. A command sent on a node's own control socket is not counted (it never reaches the hub).
- Golden fixtures: `schema/fixtures/v1/agora.v1.TaskDispatch*.*`, `agora.v1.TaskDispatched.*`, `schema/fixtures/task-dispatch/` and
  `schema/fixtures/task-dispatch-local/`.

### A kept agent's counters (ADR-0104)

One appended field; nothing published changed. No capability.

- `AgentStarted.same_process` (8): this `AgentStarted` re-states an agent whose current process the node has announced before under the
  same id: one it took up from the holder after its restart (ADR-0079, ADR-0093), or one a resync announcement re-states (ADR-0054,
  ADR-0055, `Announce::Present` and `Announce::Restart`). It is false for a new start, a resume (ADR-0060) and a restart after a crash.
- **The hub** keeps, when it is set and the agent is already listed from that producer (the key is `<producer>/<agent>`), what it summed
  for the agent: `input_tokens`, `output_tokens`, `model`, the context level and size, and its own reported cost and currency
  (`AgentSnapshot` fields 18-21). Everything else starts again as for any start: the session's options, config, commands and always
  answers (the node re-states them right after), its session id, state and interruption. Usage reported after it adds to the kept
  totals, so `usage.report` keeps the agent's earlier usage too. A view rebuilt from the log folds the same totals.
- **The window** folds it the same way: the agent's tokens, context level, own cost and the time it saw the agent start stay.
- **Compatibility.** An older hub ignores the field and starts the counters again from 0, as before. An older node never sets it, so a
  newer hub does the same. The window is served by its hub. The terminal client draws the hub's snapshot, which carries the kept totals.
- Golden fixture: `schema/fixtures/same-process/` (`crates/agora-protocol/tests/same_process.rs`); the published `AgentStarted`
  fixture is unchanged and reads as `same_process` false.

### Allowing a structured agent always for its session (ADR-0101)
Schema step approved with ADR-0101 by the maintainer on 2026-11-22. Handled by every node of this build, which advertises `approval.always`;
the hub passes it (`hubcli.rs`). The window does not branch on it: the evidence it uses is ALWAYS in a request's `scopes`, which only such a
node sets. The window's button and the terminal client's key come with the next step; until then every client sends single answers.

- **Enum** `ApprovalScope` (`common.proto`): `APPROVAL_SCOPE_UNSPECIFIED` (0, read as ONCE: what every decision meant before), `ONCE` (1),
  `ALWAYS` (2: the agent remembers the answer, as the agent defines it, ACP `allow_always`). A value this build does not know is refused
  (`protocol.invalid_message`, `field: scope`), never read as either.
- **The offer.** `ApprovalRequested` / `ApprovalSnapshot` gain `scopes` (6), `always_label` (7) and `always_option_id` (8): the answers the
  person may give after the node's policy (empty: ONCE only, as every node before said it), the agent's own name for its always option
  (untrusted text, control and format characters removed, at most 120 characters) and that one option's exact id (never altered: an id
  that is empty, longer than 128 bytes or holds such a character is never offered). The node takes them from the adapter's
  `approval/request` (`docs/specs/adapter-protocol.md`), only from an adapter that declared `approval_scopes`.
- **The decision.** `ApprovalResolve.scope` (7). UNSPECIFIED and ONCE are signed over `agora-approval-v1` exactly as before, or, when
  the request says `signed_detail` (ADR-0028 Amendment A, below), over `agora-approval-v2`. ALWAYS, only
  with `approved` and never on an `agent.` request, is signed over the domain `agora-approval-always-v1`, one NUL byte, then
  `F(node_id) F(approval_id) F(verdict) F(agent_id) F(sha256(action)) F(sha256(detail)) F(always_label) F(always_option_id)`, where `F(x)` is
  the decimal byte length of `x`, `:`, then `x` (canonical decimal, raw bytes); `verdict` is `1`; `agent_id` is the node's own id of the
  agent (`ApprovalRequested.agent_id` as the node sent it; in an `ApprovalSnapshot` the part after `<node_id>/`); the hashes are of
  `action` and `detail` exactly as announced, lowercase hex; the label and option id are as announced. Vectors:
  `schema/fixtures/signing/approval-always-v1.json` (checked in `crates/agora-protocol/tests/approval_always_signing.rs` and by the node).
- **A single decision that binds the words (ADR-0028 Amendment A).** `ApprovalRequested` / `ApprovalSnapshot` gain `signed_detail` (9):
  the node verifies a single (UNSPECIFIED or ONCE) decision on this request over the domain `agora-approval-v2`, one NUL byte, then
  `F(node_id) F(approval_id) F(verdict) F(action) F(sha256(detail))` (`verdict` `1` or `0`; `action` and the lowercase hex SHA-256 of
  `detail` exactly as announced; `F` as above). A signer that knows the field signs v2 when it is true and `agora-approval-v1`
  otherwise. The node builds the message from its own record of the request. It takes `agora-approval-v1` too, unless its policy says
  `approvals.signed_detail = required` (`optional` is the default; any other value, and an unreadable policy file, require it): then a
  v1 decision whose signature verifies is refused with `approval.signature_required` (`domain`: `agora-approval-v2`) and nothing is
  spent. The start, skip, remote-start and always decisions keep their own domains and never read the field. Vectors:
  `schema/fixtures/signing/approval-v2.json` (checked in `crates/agora-protocol/tests/approval_v2_signing.rs` and by the node).
- **The node checks, in order:** the shape (an unknown scope; ALWAYS with a denial, a grant or on an `agent.` request is
  `approval.signature_invalid`); the signature against `trusted-devices`, over the bytes the decision's scope names, so a hub that turns
  ONCE into ALWAYS or ALWAYS into ONCE fails here (`approval.signature_invalid`); the offer it stored (an Allow on a request that offers
  only ALWAYS, or ALWAYS on one that does not offer it: `approval.scope_unavailable`; a Deny needs no offer); the policy as the node
  read it at start, for the agent's own launch (`approval.scope_forbidden`); for an agent behind an ACP bridge that did not declare `approval_scopes` (one from before ADR-0101, kept
  across a node update) a single Allow while the policy refuses ALWAYS (`approval.adapter_outdated`: that bridge may answer it with the
  agent's remembered option); then expiry and single use. A refusal before expiry spends nothing: the card keeps waiting.
- **Policy.** The existing `skip_permissions` line (ADR-0059), read from the node's policy file at node start: `forbid` refuses every
  ALWAYS, `confined_only` refuses it for an agent whose process was not launched confined (one the holder runs never is; an unknown launch
  is refused), `allow` permits it; a kind whose manifest says `[structured] allow_always = false` is never offered it. Under a refusing policy
  the node leaves ALWAYS out of `scopes`. A request that offers only ALWAYS under such a policy gets no card: the node announces it and at
  once `ApprovalResolved { approved: false }` with no signer, answers the adapter denied (the agent gets `reject_once` or `cancelled`) and
  adds the conversation notice `approval.always_only_forbidden` (params `action`).
- **Cut requests (K13).** The node leaves ALWAYS out when the action, detail or ALWAYS label was cut. When only the label was cut,
  the node ends the card's detail with the existing cut marker (`…`) within 4 KiB, before storing the words a v2 answer signs.
  Clients use the marker to explain why the request can only be allowed once. Agent text that already ends with `…` also counts as cut.
  If the adapter offered only ALWAYS, there is no answer to allow and the node denies the request with `adapter.permission_unanswerable`.
- **Terminal review.** When the whole request cannot fit its box, the terminal client opens a scrollable review. After showing
  the last page, it asks for a fresh confirmation of the chosen approval. An unread request can still be denied.
- **The record.** `ApprovalResolved.scope` (6): ALWAYS for an always decision the adapter delivered, ONCE for any other person's decision,
  UNSPECIFIED for one nobody decided. `ChatEntry.permission_always` (21) marks the permission entry of an approved ALWAYS. The new event
  `AgentAlwaysAllowed` (`Event.body` 69, producer `node`: `agent_id`, `approval_id`, `action` cleaned and cut at 120 characters,
  `signer_device_id`, `at_ms`) is written only after the adapter delivered the always answer to the agent (its `approval/resolve`
  result says so: the ACP bridge answers once its writer wrote the answer to the agent's stdin; a refused or undelivered one records the
  request cancelled, as before), and only while the run of the agent's process it was delivered to is still the agent's (a former
  process's late result is audited in `ApprovalResolved` but marks no replacement). The node keeps an agent's always answers beside its kept session (`kept-<id>.pb`, at most 16) and says
  them again after the `AgentStarted` it restates (a resync, or a node that takes a kept agent up); a new process of the agent, its end
  and its interruption drop them, and a resumed agent's are not replayed.
- **The hub** relays `scopes`, `always_label` and `always_option_id` into `ApprovalSnapshot`, and derives `AgentSnapshot.always_allowed` (45):
  the actions of the agent's `AgentAlwaysAllowed`, newest last, at most 16, a repeated `approval_id` once; cleared by its `AgentExited`,
  `AgentInterrupted` and every `AgentStarted` (the restated answers that follow a restated start bring them back). A window sees
  `AgentAlwaysAllowed` when it may see the agent.
- **Compatibility.** An old window sends no scope: single answers work as before, except an Allow on a request that offers only ALWAYS
  (`approval.scope_unavailable`, the card stays; Deny works). A new window facing an old node sees no `scopes` and offers no always answer.
  An old hub drops the new fields, so its windows offer single answers only; an ALWAYS that crossed it would arrive as ONCE and fail the
  signature. An ACP bridge kept across a node update (ADR-0075, ADR-0093) until its agent restarts may still answer a single Allow with the
  agent's remembered option when the agent offers no single one; under `allow` that residual is kept (named in ADR-0101), under `forbid`
  or `confined_only` the node refuses such an Allow (`approval.adapter_outdated`).
- Golden fixtures: `schema/fixtures/v1/agora.v1.AgentAlwaysAllowed.*` and `schema/fixtures/approval-always/`.

### What runs inside a plain terminal (ADR-0094)

Schema step approved with ADR-0094 by the maintainer on 2026-11-26. No capability: an older hub stores the event and ignores it (its
body is unknown to it), an older window ignores the field.

- **The event** `AgentRunsInside` (`Event.body` 90, producer `node`: `agent_id`, `kind`). A node sends it for a running `shell` agent when
  the kind of the program in the terminal's foreground changes: the kind id of the installed manifest whose `[process] names` holds the
  foreground program's file name, or empty when no such program is in front any more. Only the node's process lookup sets it (threat
  model T70); nothing the terminal prints can. A node says the current mark again after every `AgentStarted` it restates (a resync, a
  take-up), and a new process of the agent starts with none.
- **The hub** keeps `kind` for a running agent of the producer when it is a plain kind id (1 to 64 of `a-z`, `0-9`, `-`, `_`, `.`;
  anything else is not kept and leaves the mark as it was), clears it on an empty `kind`, and on the agent's `AgentStarted`,
  `AgentExited`, `AgentInterrupted` and its node's `NodeOnline`. `AgentSnapshot.runs_inside` (46) carries it for a running agent; empty
  otherwise. A window sees `AgentRunsInside` when it may see the agent.
- Golden fixture: `schema/fixtures/v1/agora.v1.AgentRunsInside.*`; the published `AgentSnapshot` fixture is unchanged and reads as empty.

### The community theme catalog (ADR-0113)

ADR-0113 decision 6. The hub keeps a catalog of community themes that it fetched on its owner's command (`agora hub themes update`) and
checked (`docs/ux/themes.md`, "The community catalog"); a window asks the hub for it and never fetches from another origin. Added to the
schema append-only, no capability (a window sends no `Hello`; a window normally talks to the hub that served it, and an older hub that
does not know these commands refuses them, which the window treats as "no catalog"):

- `CommandRequest.theme_catalog_list` (111, `ThemeCatalogList {}`) and `CommandRequest.theme_catalog_get` (112,
  `ThemeCatalogGet { id }`): commands the hub answers itself, with no `target_node` (one that names a machine is refused,
  `protocol.invalid_message`, `field: target_node`) and never forwarded. Every signed-in person may ask, whatever their role and
  projects (viewers included); a node refuses them as unsupported.
- `CommandOk.theme_catalog_list` (33, `ThemeCatalogListResult { on, entries, updated_at_ms }`): `on` is false while the owner has not
  turned the catalog on (`agora hub themes on`), and then `entries` is empty; it is an answer, not a refusal, so a window that opens its
  theme editor writes no refused row in the owner's Activity. `updated_at_ms` is when the hub last fetched the catalog (0: never).
  `entries` are sorted by name, each a `ThemeCatalogEntry { id, name, version, author, licence, sha256, size }`: the index's id
  (lowercase letters, digits, `-`, at most 40), name, a version that only grows (a higher number is newer), author, SPDX licence, the
  SHA-256 of the file as fetched (64 lowercase hex) and its size in bytes. Every text is from the catalog's index: clients show it as
  text, never as markup.
- `CommandOk.theme_catalog_theme` (34, `ThemeCatalogTheme { entry, data }`): one theme's file exactly as the hub fetched and checked it
  (JSON text, theme format 1 or 2, at most 256 KiB). A client checks it again with its own theme rules before showing or installing it.
  Refused with `theme.catalog_off` while the catalog is off and `theme.not_found` (`id`) for an id the catalog lacks.

Golden fixtures of each case are in `schema/fixtures/theme-catalog/` (`crates/agora-protocol/tests/theme_catalog.rs`).

### Cross-device clipboard (ADR-0164)

`ClipboardCommand` (203) and `ClipboardResult` (94) are additive. They name no target node. A hub advertises `clipboard.v1` only
after it can verify device enrollment and all listed operations. The exact signed-in person comes from the session, with no
project or role override. The hub looks up the signer's registered, non-revoked ES256 key within that person's devices.

The signed-in `challenge` operation returns a random 32-byte audience for this hub process. The other operations carry a device
proof. A proof expires two minutes after its timestamp and allows at most 30 seconds of future clock skew. Each signer uses a fresh
16-byte nonce. A write retry with the same nonce and identical signed operation may return its original result. A nonce replay
with different bytes is refused. The hub never treats a nonce as used before verifying the signature and admission bounds.

The proof signs the ASCII domain `agora.clipboard.v1` followed by a zero byte, then the audience, device id, issue time, nonce,
operation tag and the operation fields below. A byte or UTF-8 string field is prefixed by its unsigned length (four big-endian
bytes). Time and revision integers are eight big-endian bytes. The operation tag is one byte (the operation's field number).
The field order is that of the operation messages, with recipient count as four big-endian bytes and each recipient in ascending
device id order. Reject repeated recipient ids. Operations with no fields still sign the tag. The signature is ES256 `r || s`.

An initial enrolled device is established only when no clipboard identity exists for that person. Thereafter an enrolled device
must approve each pending public key through an explicit confirmation on both devices. The clipboard membership also binds the original registered signing key. Clients confirm the exact
encryption key on the peer's screen and pin the fingerprint locally before encrypting for that peer. The directory
cannot bootstrap a second device after the last approved one is revoked. A missing or revoked signing device
cannot list or read clipboard content. Revoke removes a member's access and advances membership revision. A device accepts
entry keys only for the clipboard key it enrolled. The encryption key is RSA-OAEP-3072 with SHA-256 and a public key encoded
as SPKI DER, distinct from the ES256 key. Each put encrypts its preview and body with the same fresh AES-256-GCM content key
and different 96-bit IVs, binding the item id and the preview or body role as associated data. For each recipient, the
content key is wrapped under its approved RSA key with the item and recipient identifiers included in the OAEP label.

`put` is checked against the current membership revision and clear generation. A put from before a clear must not repopulate the
clipboard. The hub keeps sealed data in a bounded in-memory account buffer, assigns the creation time and expires entries after
15 minutes. Recently seen item identifiers are kept in a bounded in-memory ledger for a further 15 minutes
without payloads, so evicted, expired or cleared entries cannot be renewed by a retry. There are at most ten entries per person. `list` carries the preview and key for this device only. `take` adds the
sealed body for one entry. Recipient envelopes authorize decryption, not membership or output into a terminal. `clear` removes
the account's entries and advances its generation. No command carries plaintext, and none is exposed to the mesh or replicas.

`remove` (ADR-0164 Amendment B, capability `clipboard.remove.v1`, operation tag 11 followed by the item id) takes one of the person's
entries off the buffer for every device. Any enrolled device of the person may send it, as for `clear`. Its answer `removed` is false
when the entry was already gone (expired, removed or cleared): a remove is idempotent. The id stays in the recently-seen ledger, so a
retried `put` of it is answered with its first expiry and never listed again, and the clear generation is not advanced. A window that
is not offered `clipboard.remove.v1` hides an entry in that window only.

### Per-person settings (ADR-0113)

ADR-0113 decision 6, build step 4: the hub keeps each person's own settings value so their devices agree; today one key, `themes` (the
person's themes, kept packs and theme choice, `docs/ux/themes.md` "Keeping themes the same on your devices"). New messages in
`schema/agora/v1/settings.proto` and new arms of `CommandRequest` (`user_settings_get` 118, `user_settings_set` 119) and `CommandOk`
(`user_settings` 38); nothing published changed. No capability: a window sends them to any hub, and an older hub refuses them (it cannot
name the command: `auth.forbidden` with the `action` `None`, the name of a request with no command), which the window takes as "this hub keeps nothing; themes stay in this browser".
Answered by the hub itself, for any signed-in person (owner, member or viewer alike, ahead of the routing that limits a viewer or a
member's projects); one that names a node (`target_node` not empty) is refused with `protocol.invalid_message` (`target_node`). A node
never receives them (refused as unsupported).

- **`UserSettingsGet { key }`** → `UserSettingsValue { key, value, version, updated_ms, tag }`: the caller's own value. One never written is
  version 0 with an empty value (an answer, not a refusal).
- **`UserSettingsSet { key, value, base_version }`** → `UserSettingsValue` with the new version: replaces the caller's own value when
  `base_version` is the current version (0 for none yet), and raises the version by one. Otherwise `settings.stale` (`version`, the current
  one) and nothing changes: another window wrote first, so the client reads again, merges and writes again. A value over 262144 bytes is
  `settings.too_large` (`max`), refused whole before anything is read or written.
- **The tag** (`UserSettingsValue.tag`, 32 lowercase hex): random, made by the hub once per person and sent with every value; it names
  nobody. A person removed and added again gets a new one. A client keeps the tag it last synced with and takes a value with another tag
  (or none) as someone else's: it merges nothing of its own into it.
- **Limited.** At most 60 `UserSettingsSet` per person a minute, across all their windows: past that `rate.limited` (`limit`) and nothing
  changes; only the first refusal in a minute is an audit row.
- **Opaque and per person.** `value` is bytes the hub never parses, checks or shows; every client checks what it reads. The value is
  keyed by the session's person (`owner` on a hub with one person) and the key, never by anything the request names, so nobody reads or
  writes another person's. `key` is a closed set (`themes`, `agent_names` from ADR-0140, `projects` from ADR-0157, and `ready_presets` from ADR-0096, a person's Helper presets, `frame_colours` from ADR-0113, the colours they chose for machines and projects, and `usage_accounts` from ADR-0156 Amendment A, the machines they called one account in Usage, and `read_marks` (t-13484), what they have read, so their other windows show it as read; and `agent_looks` from ADR-0140 Amendment A, the character or emoji they chose for an agent; display only); any other is `protocol.invalid_message` (`key`). Removing a person forgets
  their values. The hub keeps them in its database (schema 17, table `user_settings`).
- **Audit.** A write is a row of the person (`settings.set`, its `node` the key, `themes`) with the outcome (`ok`, `settings.stale`,
  `settings.too_large`, ...) and nothing of the value; a read writes no row, nor does a stale write (it changed nothing, and the client
  writes again after merging) or a kept write of `read_marks` (what a person has read is no setting they changed). A refused one is a row.
- Golden fixtures: `schema/fixtures/v1/agora.v1.UserSettings*` and `schema/fixtures/user-settings/`
  (`crates/agora-protocol/tests/user_settings.rs`).
### Plugins (ADR-0114)

Schema step of ADR-0114 decision 6 (Accepted). New messages in `schema/agora/v1/plugins.proto` and new arms of `CommandRequest`
(`plugin_list` 113, `plugin_fetch` 114, `plugin_grant_list` 115, `plugin_grant_set` 116, `plugin_grant_remove` 117) and `CommandOk`
(`plugin_list` 35, `plugin_fetch` 36, `plugin_grant_list` 37); nothing published changed. No capability: a window sends them to any hub,
and an older hub refuses them (the window then has no hub plugins). Every one is answered by the hub itself, for any signed-in person
(owner, member or viewer alike, ahead of the routing that limits a viewer or a member's projects); one that names a node
(`target_node` not empty) is refused with `protocol.invalid_message` (`target_node`). A node never receives them (refused as
unsupported). No message installs or removes a plugin: the owner does, on the hub's machine (`agora hub plugin add FILE | list |
remove ID`, docs/ux/plugins.md).

- **`PluginList`** → `PluginListResult.plugins`: each installed plugin by id: `plugin_id`, `version`, `name`, `capabilities` (from the
  manifest the hub checked), `sha256` of the whole package, `size` (at most 2 MiB) and `installed_ms`. A hub keeps at most 16.
- **`PluginFetch { plugin_id, sha256, offset }`** → `PluginFetchResult { plugin_id, sha256, total_size, offset, data }`: at most 512 KiB of
  the package from `offset`, empty at the end (a frame carries at most 1 MiB). `plugin.not_found` (`plugin_id`) unless that plugin is
  installed with that package (removed, or replaced by another version); an `offset` past the end is `protocol.invalid_message`
  (`offset`). The window joins the pieces, checks that they hash to `sha256`, and checks the package again as a file
  (docs/ux/plugins.md, "The package"); the manifest must name the listed id and version.
- **`PluginGrantList`** → `PluginGrantListResult.grants`: the caller's own grants, one per plugin: `plugin_id`, the `version` it was given
  for (possibly older than the installed one), `seen` (what that version asked for), `granted` (what the person allowed, each in
  `seen`) and `set_ms`. A window holds a plugin whose installed version asks for a capability not in `seen`.
- **`PluginGrantSet { plugin_id, version, granted, sha256 }`** → `Empty`: replaces the caller's grant for that plugin. `plugin.not_found`
  unless `version` with the package `sha256` (the one the person was shown) is the installed one; `protocol.invalid_message` (`granted`) for a capability that version does not ask for. The hub records
  `seen` from the installed manifest and `granted` in the manifest's order.
- **`PluginGrantRemove { plugin_id }`** → `Empty`: forgets the caller's grant (stop showing it); none is not an error.
- **Kept per person.** Grants are keyed by the person (`owner` on a hub with one person) and plugin id. Removing a plugin forgets everyone's
  grant for it; removing a person forgets theirs. At most 30 grant changes (`PluginGrantSet` and `PluginGrantRemove`) per person a minute:
  past that `rate.limited` (`limit`), nothing changes, and only the first refusal in a minute is an audit row (ADR-0113 step 4 review).
  Setting and removing a grant are audit rows of the person (`plugin.grant`,
  `plugin.ungrant`); adding and removing a plugin are the owner's (`plugin.add`, `plugin.remove`). The row's `node` names the plugin
  (`<id>` or `<id>@<version>`), as a `user.*` row names the person.
- Golden fixtures: `schema/fixtures/v1/agora.v1.Plugin*` and `schema/fixtures/plugins/` (`crates/agora-protocol/tests/plugins.rs`).
- **`PluginCatalogList`** (ADR-0114 decision 7, build step 4; `CommandRequest.plugin_catalog_list` 120, `CommandOk.plugin_catalog_list`
  39) → `PluginCatalogListResult { on, entries, updated_at_ms }`: the community catalog's plugins as the hub kept them from the last index
  whose signature it verified under the key its owner pinned (docs/ux/plugins.md, "The community catalog"), ordered by name then
  `plugin_id`. Each `PluginCatalogEntry` is `plugin_id`, `name`, `version`, `author`, `licence`, `description` (empty when none),
  `capabilities` (rung-1 names), the archive's `sha256` and `size`; all of it is the index's text, shown as text. While the owner has the
  catalog off: `on: false` and nothing else (not an error). With no key pinned, or a key pinned since the last fetch: `on: true` with no
  entry and `updated_at_ms` 0. Read only and answered like the others above (any signed-in person; `target_node` refused; a node never
  receives it; no capability, an older hub refuses it and the window shows no catalog). No message installs, upgrades or fetches a
  catalog archive: the owner does, on the hub's machine (`agora hub plugins install|upgrade ID`). Golden fixtures:
  `schema/fixtures/plugin-catalog/` (`crates/agora-protocol/tests/plugin_catalog.rs`).
- **The gallery's fields** (ADR-0120, additive). `ThemeCatalogEntry` gains `added` (8, `YYYY-MM-DD`, the day the catalog first listed
  it; empty when its index is format 1 or gives none) and `popularity` (9, the number the catalog publishes, 0 to 1 000 000 000; 0 when
  none; never counted by Agora). `PluginCatalogEntry` gains the same as `added` (10) and `popularity` (11), and `screenshots` (12), one
  alt text per screenshot the hub kept (an empty string for one without), in the index's order.
- **`PluginCatalogScreenshot { plugin_id, index }`** (ADR-0120; `CommandRequest.plugin_catalog_screenshot` 121,
  `CommandOk.plugin_catalog_screenshot` 40) → `PluginCatalogScreenshotResult { media_type, data, alt }`: screenshot `index` (from 0,
  as `PluginCatalogEntry.screenshots` lists them) exactly as the hub fetched and checked it, `image/png` or `image/webp`, at most 512 KiB
  and 2560 × 1600 pixels. Refused with `plugin.catalog_off` while the catalog is off and `plugin.not_found` (`plugin_id`) for a plugin
  or index it does not have (none with no key pinned, or one pinned since the last update). Answered like `PluginCatalogList` (any
  signed-in person; `target_node` refused; a node never receives it). A window checks the first bytes again and shows it only as an
  image (a `data:` address with the fixed media type). Golden fixtures: `schema/fixtures/catalog-gallery/`
  (`crates/agora-protocol/tests/catalog_gallery.rs`).

### Installing an agent from the window (ADR-0142)

Three commands, client → hub → node, relayed by the hub only from an owner's session and only to a node with the capability
`agents.install` (a node offers it at each dial while its policy allows installs and the owner kept a signed list on the machine with
`agora agent source add FILE`, `<AGORA_HOME>/agent-list.json`; the hub refuses the three commands from anyone but the unscoped owner
outright and sends them only to a node that offers it, else `protocol.capability_missing`): `AgentPackageList` (159)
answers `AgentPackageListResult` (CommandOk 67), what the node's signed list offers here and what is installed, read with no network and
no signature; `AgentInstallPlan` (160) answers `AgentInstallPlanResult` (68), the node's own plan of the install (`AgentInstallAction`,
every field the person signs) and its `action_hash`, SHA-256 over `agora_protocol::agent_install::action_bytes` (`agent-install-action-v1`);
`AgentInstall` (161), signed by the person's device over `agent-install-v1` (`F(node_id) F(name) F(version) F(hex(action_hash)) F(nonce)
F(expires_at_ms)`, vectors in `schema/fixtures/signing/agent-install-v1.json`), answers `AgentInstallStarted` (69) at once. The node
verifies the device (a device limited to projects may not install), the expiry (at most 10 minutes) and a nonce never used, plans again
under its install lock and refuses a plan whose hash differs (`agent.install.approval_mismatch`); its policy line `agents.install = off`
refuses every install (`node.policy_denied`, `rule = install_off`). The signature, the device, the expiry and the nonce are checked where
the hub's command enters (a node that cannot check signatures refuses it, `rule = install.authorization`; the routed command is tried once,
never again on a lost answer); the local socket is the owner. Before answering, the node also plans once without the lock, so a plan that
no longer matches is refused at once; a second install while one runs is `agent.install.in_progress`. This step offers only the list's own
version: another `version` is `agent.install.not_offered` (`detail = version`). Going back (ADR-0142 item 6) is the list's own version when
it is below the installed one: the plan's change is `GO_BACK`, and a signature approves it only when the request named that version
outright (`AgentInstallPlan` and `AgentInstall` with `version` set); for "the list's version" (`version` empty) it is
`agent.install.downgrade`. ADR-0142 Amendment A: `AgentPackage.kept_versions` (9) lists the versions the machine keeps from earlier
installs that it may go back to (strictly below the installed one, inside the entry's `range`, installed from the entry's current
publisher and key as the `.agora-origin` record each install writes says, in folders others cannot write; none under `pin` or `track`). A plan for
one is a re-link of its folder with no download: `installer = "kept"`, `url`, `archive_path` and `signature_key` empty, `sha256` the
program's as the node reads it, `change = GO_BACK`; it is approved as above, and under the install lock the node reads the program again
(a changed folder is `agent.install.approval_mismatch`), runs the entry's `verify`, then moves the launcher. Rung-3 results with no code of their own on the wire
are carried by the nearest one with their word first in `detail`: a launcher name another agent owns as `not_offered`
(`conflict_...`), a missing `curl` or `ssh-keygen` as `unsupported_platform` (`tool_missing_...`), a file system failure the system
refused for want of rights as `needs_admin`, any other as `internal` (`incident_id = agent_install_<io kind>`). The outcome is the event `AgentInstallFinished` (111), recorded by
the node; agents already running keep the old program. Errors: the sixteen `agent.install.*` codes (error-codes.md), each with `name` and
a stable `detail` word. No mesh tool installs, and an agent's message never fills a field of these commands.

### Running an agent's own updater from the window (ADR-0166; t-5518, schema step)

For a program the owner installed outside `<AGORA_HOME>/agents/` (`yours = true`), whose kind's manifest on the node declares
`[update]`. Two commands, client → hub → node, relayed by the hub only from the unscoped owner's session (refused outright for anyone
else) and only to a node with the capability `agent.self_update.v1` (else `protocol.capability_missing`); named in this step, offered by
no node or hub until their build steps. `AgentSelfUpdatePlan` (204: `kind`, `check` for the manifest's non-mutating `[update].check`,
`allow_while_running`) answers `AgentSelfUpdatePlanResult` (CommandOk 95): the node's own plan from its own manifest and program lookup
(never from anything the hub sent): `node_id`, `kind`, `check`, the resolved `executable`, the exact `argv`, `from_version` from the
manifest's version probe, `allow_while_running`, the kind's running agents (`running_agent_ids`, shown, not signed) and `action_hash`,
SHA-256 over `agora_protocol::agent_self_update::action_bytes` (`agent-self-update-action-v1`, then `F(node_id) F(kind) F(check)
F(executable) F(count) F(arg)… F(from_version) F(allow_while_running)`, a bool as `1` or `0`). `AgentSelfUpdate` (205: `kind`, `check`,
`action_hash`, and an `AgentInstallAuthorization`-shaped authorization) is signed by the owner's device over `agent-self-update-v1`
(`F(node_id) F(kind) F(check) F(hex(action_hash)) F(nonce) F(expires_at_ms)`; vectors in
`schema/fixtures/signing/agent-self-update-v1.json`; never valid as `agent-install-v1` or the other way round) and answers
`AgentSelfUpdateStarted` (CommandOk 96, `update_id`) at once. The node checks the device, the expiry (at most 10 minutes) and a nonce
never used, plans again under its install lock and refuses a plan whose hash differs (`agent.update.approval_mismatch`: the manifest's
argv, the resolved program or the version drifted), refuses while agents of the kind run unless the signed plan allowed it
(`agent.update.running`), and refuses under `agents.install = off` or `agents.self_update = off` (`agent.update.policy_off`). While it
runs, each bounded output line (at most 512 bytes, the node's known secret values replaced, controls other than tabs removed) goes as an
encoded `AgentSelfUpdateOutput` on the events stream, frame kind 8 `AGENT_SELF_UPDATE_OUTPUT`, memory only and to the owner's windows
only, never an event in the store (ADR-0022); `seq` counts from 1 per run, so a gap shows dropped lines. The outcome is the event
`AgentSelfUpdateFinished` (130, the owner's only), recorded by the node: `from_version`, `to_version` read by the probe after a
successful run, or an `agent.update.*` code with a stable `detail` and the updater's `exit_code`. Agents already running keep their
program. No mesh tool runs an updater, and an agent's message never fills a field of these commands. Built so far: the schema step,
the manifest's `[update]` (`docs/specs/agent-manifest.md`) and the node (t-5518 step 2b, `crates/agora-node/src/self_updates.rs`): it
offers `agent.self_update.v1` under `agents.self_update` (`on` by default; `off`, a typo, an unreadable policy file or
`agents.install = off` switch it off), verifies the signature where the hub's command enters, plans and runs as above (10 minutes,
then its process tree is ended; the version probe 5 seconds), and records a run its own stop cut off as `agent.update.failed`
(`interrupted`) at its next start. The hub (t-5518 step 3a) agrees on the capability and relays kind 8 to the owner's own windows
only (unscoped, the owner's role), memory only: a line is named after the link's node whatever it says, cleaned and cut to 512 bytes
again, at most 400 per update and 100 at once then 50 a second per link; a window that reads too slowly loses lines. A link that did
not agree has its kind-8 frames ignored. `AgentSelfUpdateFinished` is kept in the log and sent to the owner's windows only. The node
queues at most 256 lines for its link (more are dropped) and sends them after its events, 32 per turn of its loop.

ADR-0181 extends the owner-only result under `agent.self_update.v1` with `latest_version` (10).
A signed, explicit check must succeed, report an exact result under the manifest templates, and
probe the same installed version before and after the check. Equality means current and a greater
version means available. An empty field, including on an older node, gives no availability evidence.
The event time dates the check. Field 11, `checked_program_sha256`, is the lowercase hexadecimal SHA-256
of the UTF-8 executable path in the checked plan. Reuse requires the same machine, kind, path and version.
Filtering a batch to known updates still uses freshly reviewed plans and the existing signatures.
See `schema/fixtures/agent-self-update/agora.v1.Event.checked.json`.

Which kinds update themselves (ADR-0166 Amendment A, t-6441): `AgentKind.self_update` (14) is true when the node would plan the kind's
update, by the same rule as the plan: its manifest has `[update]` and the command's first word is the program `[process] launch`
starts. `AgentKind.update_check` (15) is that, and `[update].check` starts with the same program, so a plan with `check` is not refused
for want of one. Both come from the manifest only: not the node's policy (`agents.self_update = off` withholds the capability, so a
window lists none) and not whether the program is found (`installed` says that). A kind from the ACP registry says neither, and they
name no path and no version. Old nodes send both false, and a window that sees no kind of a machine say `self_update` keeps offering
what it did before. Golden fixture: `schema/fixtures/agent-self-update/agora.v1.CommandOk.kinds_self_update.json`.

### A new folder or a clone from the Start an agent dialog (ADR-0171; t-5890, schema step)

Three commands, client → hub → node, relayed by the hub from the people who may start an agent in that place (ADR-0171 decision 5:
the unscoped owner, and a member or an owner's device limited to projects inside a folder of their projects, step 3 below; a viewer
never, `auth.forbidden`), and only to a node with the capability named (else
`protocol.capability_missing`). Both capabilities are named in this step and offered by no node or hub until their build steps; a node
will offer each only while its policy key (`files.folder_create`, `git.clone`; `on` by default) is on.

- `FolderCreate` (209: `parent`, `name`, `authorization`), capability `files.folder_create.v1`, makes one folder `name` inside
  `parent` and answers `FolderCreateResult` (CommandOk 98: the canonical `path`, which the dialog's browser opens). `name` is one path
  part: not empty, at most 255 bytes, no `/` or `\`, not `.` or `..`, nothing the machine's file system refuses (checked in
  `agora-platform`; else `files.folder_name` with a `reason`). An existing name is refused (`files.folder_exists`), never reused.
- `RepoClone` (210: `address`, `parent`, `name`, `branch`, `submodules`, `authorization`), capability `git.clone.v1`, answers
  `RepoCloneStarted` (CommandOk 99: `clone_id`, the target `path`, the normalized `address`) at once and runs `git clone` on the node
  with the machine's own credentials. Addresses: `https://…`, `ssh://…`, scp-like `user@host:path` (an IPv6 host in brackets), and
  `owner/repo`, which means
  `https://github.com/owner/repo.git`; never `file://`, `ext::`, a local path, one starting with `-`, or one with a user:password part
  (`git.clone_address` with a `reason`). git runs with `-c protocol.file.allow=never -c protocol.ext.allow=never`,
  `GIT_TERMINAL_PROMPT=0` and no stdin; submodules only when `submodules` is set; an empty `name` is the repository's name and an
  empty `branch` the remote's default. The target must not exist yet or be an empty folder (`git.clone_target`). Thirty minutes at most.
- `RepoCloneCancel` (211: `clone_id`), capability `git.clone.v1`, answers `empty` and stops a running clone. It is not signed: it can
  only stop work.

Over the hub `FolderCreate` and `RepoClone` carry a `DirectoryAuthorization` (a trusted device, a 32-hex nonce never used, an expiry
within five minutes, the same nonce cache and device project limits as a directory action), signed over their own bytes, never
`directory-action-v1`: `folder-create-v1`, one NUL byte, then `F(node_id) F(parent) F(name) F(nonce) F(expires_at_ms)`; and
`repo-clone-v1`, one NUL byte, then `F(node_id) F(address) F(parent) F(name) F(branch) F(submodules) F(nonce) F(expires_at_ms)`
(`F(x)` is the decimal byte length, `:`, then `x`; the address exactly as the window sent it; a bool as `1` or `0`;
`agora_protocol::repo_clone`; vectors in `schema/fixtures/signing/folder-create-v1.json` and `repo-clone-v1.json`). The node's own
control socket (owner only) needs no signature. While a clone runs, its progress goes as an encoded `RepoCloneProgress` (`clone_id`,
`node_id`, `seq` from 1 per clone so a gap shows dropped lines, one `line` of at most 200 bytes with any address's userinfo removed and
control characters dropped, `percent` or 0) on the events stream, frame kind 9 `REPO_CLONE_PROGRESS`, at most two a second, memory
only and to the window sessions of the person who asked for it only (the newest 8 of theirs open, so a reload or another window
of theirs follows it; t-6143), never an event in the store (ADR-0022). The outcome is the event `RepoCloneFinished`
(131: `clone_id`, `node_id`, the normalized `address`, `path`, and on failure a `git.clone_*` `error_code`, its stable `detail` and
git's `exit_code`), recorded by the node as the audit; it reaches the owner's windows only until the hub step also gives it to the
session that asked. On a failure nothing was put in the target folder (git cloned into the node's staging, which goes), and a folder the node made for it is taken back while still empty. A missing or refused credential is `git.clone_auth` (`host`);
a time-out, a cancel or a non-zero exit is `git.clone_failed` (`detail`: `timeout`, `cancelled`, `exit`, `start`, `place`, `interrupted`). A clone into a
project's folder adds no project; starting an agent there does, as before. No mesh tool makes folders or clones, and an agent's message
never fills a field of these commands. Threat model: T133.

**The node step (t-5890 step 2a, `crates/agora-node/src/clones.rs`).** A node offers `files.folder_create.v1` and `git.clone.v1` in
its `Hello` while its policy file allows each (`files.folder_create = on | off`, `git.clone = on | off`, `on` by default; a typo or an
unreadable file is `off`); switched off it refuses with `node.policy_denied` (`rule`: `folder_create_off`, `git_clone_off`). A routed
`FolderCreate` or `RepoClone` is checked where the hub's command enters the node (`grants::folder_action`, a device project limit judged
on `parent`); a node that cannot check signatures refuses them (`node.policy_denied`, `folder.authorization`). `parent` must be an
absolute folder that exists, opened by handle and checked to be the folder it named, and never one of the node's own (its data folder,
its workspaces' folder), else `protocol.invalid_message` (`parent`, or `directory.protected`). The address is checked before git sees
it: an `https://` address with any user part is `userinfo` (a token is usually put there), an `ssh://` or scp-like one may name a bare
user but no password; a host or path starting with `-`, `::` transport syntax, `http://`, `git://` and every other scheme are `scheme`.
The echoed and audited address is the normalized one. A `branch` is a plain ref name (no leading `-`, space, `..`, `~^:?*[\`), else
`protocol.invalid_message` (`branch`). The node makes the target folder first (or opens the empty one it was given) through the
parent's open handle, never through a link, and it must be where it was asked; git clones into that folder. git runs as `git -c protocol.allow=never -c protocol.https.allow=always -c
protocol.ssh.allow=always -c protocol.file.allow=never -c protocol.ext.allow=never clone --progress [--branch B]
[--recurse-submodules] -- ADDRESS TARGET` in the parent folder, with `GIT_ALLOW_PROTOCOL=https:ssh`, `GIT_TERMINAL_PROMPT=0`,
`GCM_INTERACTIVE=never`, no `GIT_ASKPASS`/`SSH_ASKPASS`, the node's environment without `AGORA_*`, no input, in its own process tree
ended whole at a cancel or after 30 minutes. At most 8 clones run at once (`node.resource_limit`, `git.clone`). Output lines split on
`\n` and `\r`; git's last lines are read only to tell `git.clone_auth` from `git.clone_failed` and are never sent unclean. On a failure,
while the target is still that folder (opened again through the parent's handle, which refuses a link or a junction at its name), the
folder the node made is removed, or the contents of the empty folder it was given (`remove_dir_all`, which removes a link inside as
itself and never follows one).
A clone the node's stop cut off is recorded at its next start as `git.clone_failed` (`interrupted`). Until the hub step agrees on the
capabilities a node's progress lines go nowhere and the hub sends it neither command.

**The hub step (t-5890 step 2b, `crates/agora-hub/src/clone_watch.rs`).** The hub agrees on both capabilities. When a node's `RepoCloneStarted`
answer passes back to the window session that sent the `RepoClone`, the hub follows that node's clone id for that session (memory
only, at most 64 clones, each at most 35 minutes). A node sends its progress lines as kind 9 frames only on a link that agreed on
`git.clone.v1` (lines made while no such link is up are dropped, at most 64 kept for it). The hub takes a kind 9 frame only from such
a link, names it as that link's node whatever it says, drops control characters and cuts the line to 200 bytes again, passes at most
one line per 400 ms of each clone, and puts it in that session's inbox (16 lines; a full one drops). A line for a clone no session
follows, or from another machine, goes nowhere. The node's `RepoCloneFinished` ends the following; so does the session's end, so a
window that connects again is not sent lines meant for its earlier session.

**Members (t-5890 step 3, ADR-0171 decision 5).** A member's session, or an owner's device limited to projects, is relayed a
`FolderCreate` or `RepoClone` only when `parent` lies in a folder of a project granted to it on that machine, judged as a folder listing
is (`Scope::command_allowed`: an absolute path, no `.` or `..` part, the project of the nearest folder the machine reported, none when
two projects share that depth), and a `FolderCreate` name (or a non-empty `RepoClone` name) is one plain part; else `auth.forbidden`
(the command's name). Its `RepoCloneCancel` is relayed only for a clone the hub follows that the same person asked for, from any of
their windows, the asking one closed or not (`CloneWatch::asked_by`; the hub keeps the asker for the clone's life, until its
`RepoCloneFinished` or 35 minutes, t-6143), else `auth.forbidden` (`RepoCloneCancel`), since a machine stops a clone by its id alone;
the unscoped owner stops any, and its stop of another person's clone is audited as `RepoCloneCancel[asker=<person>]`. A
`RepoCloneFinished` reaches every window that holds the project its `path` is in (the asker among them); progress lines go to the
asker's own sessions only. The machine stays the final judge. A routed `FolderCreate` or `RepoClone` (one that carries an
`authorization`) goes only into a parent spelled as its real path, no link and no `..` on the way, as a start's folder must (else
`protocol.invalid_message`, `parent`), for every device, so the spelling the hub judged is the folder the machine opens; the local
socket (the owner) still follows links. A device the machine limits to projects is judged twice by its own records: as the request
spells the parent (`grants::folder_action`) and by the real path of the parent it has open (`Grants::opened_folder_allowed`,
`Place::Opened`, never resolved again; the handle's path from `/proc/self/fd` on Linux, `F_GETPATH` on macOS and
`GetFinalPathNameByHandleW` on Windows), else `auth.forbidden` (`action: directory`). A new folder is made through the parent's open
handle; a clone's target folder is made or checked through it too and held open, and git never writes by a path inside the project
(t-6112): it clones into the node's own private staging below its data folder, and after a clean exit the node moves what it cloned
into the held target folder through the two handles, never replacing anything, so a folder above the target swapped for a link while
git runs moves nothing outside; `RepoCloneFinished`'s `path` is where the held folder then is. On another volume than the node's data
folder what git cloned is copied in through the handles instead (folders made new, files written new with their permission bits, links
copied as links, nothing followed). A move or copy that fails is `place`, a cancel during a copy `cancelled`; either way what was put
in the target is taken back through the handles.
The window offers the dialog's
new folder and clone to every person who may change things (not a viewer), and looks a typed clone folder up first
(`DirectoryList`) to sign its real path; an older hub refuses a member's with `auth.forbidden`.

### Signing an ACP agent in from the window (ADR-0092 decision 4, option A; t-606)

Capability `agent.sign_in.v1` (offered by a node once its handlers are built). A start the ACP bridge refuses as
`agent.sign_in_required` is kept by such a node, in memory only, as a **pending sign-in** under the id that start would have had: the
start's answer is still that error, unchanged, and the event `AgentSignInRequired` (112: `agent_id`, `kind`, `project_id`,
`methods`, `expires_at_ms`) announces the methods the node can run (`SignInMethod`: `id`, `name`, `description`, `kind` AGENT or
TERMINAL, a terminal method's `args` and `env_names`; env values never leave the node). A confined agent that offers no method it could run there (macOS: only agent methods, which open a browser) is refused as `agent.sign_in_confined` instead, and nothing is kept (F2460). It is not an agent: no `AgentStarted`, no
terminal, no ledger entry; it ends with `AgentSignInEnded` (113: `outcome` STARTED, FAILED, EXPIRED or STILL_REQUIRED), after
`expires_at_ms`, or with the node process (the hub drops a node's pending sign-ins at its next `NodeOnline`); `Snapshot.sign_ins` (15,
`SignInSnapshot`: `node_id`, `required`, `terminal_id`) carries the pending ones to a window that reloads. `AgentSignIn` (162:
`agent_id`, `method_id`, `method_hash`, `authorization`), relayed by the hub only from the owner's session, is signed by the person's
device over `agora-agent-sign-in-v1` (`F(node_id) F(agent_id) F(method_id) F(hex(method_hash)) F(nonce) F(expires_at_ms)`), where
`method_hash` is SHA-256 over `agora_protocol::sign_in::method_bytes` (`agora-agent-sign-in-method-v1`; vectors in
`schema/fixtures/signing/agent-sign-in-v1.json`); the node checks it against its own copy of the method. It answers
`AgentSignInAccepted` (CommandOk 70: the `terminal_id` a TERMINAL method runs in, the owner's only) at once; the outcome follows as
`AgentSignInEnded`; with STARTED comes the ordinary `AgentStarted` of the same id (recorded just before it, once the start
succeeded). A TERMINAL method's program runs in the terminal `t-signin-<agent_id>` (its `TerminalOpened` names no agent, its
`TerminalClosed` comes before the start runs again); `AgentSignInAccepted.terminal_id` and, while it runs, `SignInSnapshot.terminal_id`
name it. Only `TerminalSubscribe`, `TerminalInput` and `TerminalResize` reach it. Between the node and its ACP bridge (adapter
protocol): the notification `auth/required` (`AuthRequiredParams`, the agent's methods, raw and bounded) and the request
`auth/authenticate` (`AuthAuthenticateParams`), sent only for an agent method the bridge listed. Errors: `agent.sign_in.not_pending`,
`method_unknown`, `approval_mismatch`, `busy`; the device, signature, nonce and expiry as for other signed commands. The design and
its rules: `docs/design/acp-authenticate.md`.

### Node updates from the hub (ADR-0019 Amendment A; t-601, being built)

Schema `release.proto`. Capabilities `node.update.v1` (a node that applies updates from the hub) and `hub.releases.v1` (a hub that
keeps releases); a peer without them keeps today's behaviour, and the window offers nothing for a node without `node.update.v1`.
`ReleaseList` (163: `channel`) answers `ReleaseListResult` (CommandOk 71: the `releases` the hub keeps, each a `ReleaseEntry` with its
targets and the published `agora-manifest.json` and its signature as they are, newest first, and the hub's own version). The hub
answers it from `<hub dir>/releases` (`agora hub releases add`): to the owner's window for `channel` `stable`, `preview` or empty
(every channel), refusing a member or a viewer (`auth.forbidden`) and a request that names a node; to a node only for `stable` or
`preview` (the channel it follows), never every channel. A hub that keeps no releases folder answers `protocol.capability_missing`
(`hub.releases.v1`). What the hub hands on is checked on the node again under its own pin before anything is used. ADR-0142
Amendment B (t-948): in a node's answer, never the window's, the newest entry that has a first-party agent list (kept by `agora hub
releases add`) carries it whole in `agent_list` (8, `agora-agent-list.json` as published) and `agent_list_sig` (9, its SSHSIG under
`agora-agent-list`); the hub leaves both empty when the answer with them would encode to more than the frame's payload less 64 KiB.
A node asks `ReleaseList` for this about two minutes after it starts and then every 24 h (every 5 min while the hub cannot be reached),
each wait lengthened by an offset of up to 10 min from its node id so a hub's nodes do not ask at once (`update.auto`'s own rounds take
it too) and keeps the list only when it opens under its own pin and first-party record
(`docs/specs/agent-packages.md`, "The first-party list"); a refusal is a line in the node's log (once for each release and reason) and
never touches an update. The hub reads a kept release's files only as regular files of their own, never through a link.
Fixture: `schema/fixtures/agent-list-hub/`. ADR-0142 Amendment C (an installer that writes a folder of files, for Codex; its
schema step, the rest from its build steps): a window that can show a tree plan's files before it is signed says so with
`AgentPackageList.tree` (1) and `AgentInstallPlan.tree` (3); a tree plan carries `installer = "archive-tree"`, `archive_root` (19, the
folder in the archive) and `files` (20, `AgentInstallFile { path = 1; exec = 2 }`, each path relative to the root), and its
`action_hash` is over `agent-install-action-v2` (v1's fields, then `F(archive_root)`, `F(count)` and per file `F(path)` `F(exec as 0 or
1)`; vectors in `schema/fixtures/signing/agent-install-v2.json`), while every other plan keeps `agent-install-action-v1` byte for byte.
Since `installer` chooses the domain, a v1 action's bytes do not cover `archive_root` or `files`: a node refuses any action whose
`installer` is not `archive-tree` but carries a non-empty `archive_root` or `files`, and an `archive-tree` action with no files, so
unsigned tree fields can never ride a signed plan (`tree_fields_agree`, checked when a plan is answered and when an install is
approved). A node lists a tree entry as `AGENT_PACKAGE_STATE_NOT_OFFERED_HERE` to a request without `tree`, refuses its plan then
(`agent.install.not_offered`, `detail = window`), and lists an entry of a kind it does not know (a format-2 list's) as not offered
here.
The release's second list, `agora-agent-list-2.json` (format 2) and its SSHSIG under `agora-agent-list-2`, rides in `ReleaseEntry.
agent_list_2` (12) and `agent_list_2_sig` (13) under the rules of 8 and 9, after the first list and before the detection rules. The
capability `agent.install.tree.v1` is named, reserved and unused: a window sends no Hello capabilities, so the requests' `tree` carry
its word, and the node gates on them. Fixtures: `schema/fixtures/agent-install-tree/`. ADR-0117 Amendment A step S4 (t-3857): the same way, the newest entry that has a signed
detection-rule list (kept by `agora hub releases add`, at most 256 KiB) carries it whole in `detection_rules` (10,
`agora-detection-rules.json` as published) and `detection_rules_sig` (11, its SSHSIG under `agora-detection-rules`), only in a node's
answer, never through a link, and only in the room the agent list leaves: the hub settles the agent list first, then leaves both
rule fields empty when the answer with them would encode to more than the frame's payload less 64 KiB. A hub of 0.3.58 or older leaves
them empty. The node reads them in the same rounds, only while its own policy says `manifests.updates = on` (read again each round;
off by default, and the hub cannot turn it on), keeps the list only when it opens under its own pin and its own rule-list record
(`manifests::rule_updates::keep`), and its manifests take it when they load next; a refusal is a line in its log (once for each
release and reason) and the kept list stays. Fixture: `schema/fixtures/rules-list-hub/`. `ReleaseFetch` (164:
`version`, `target`), from a node, answers `ReleaseFetchResult` (72: the dynamic `stream`, `size`, `sha256`) and sends the binary on
that stream with credits: frame kinds `RELEASE_DATA` (23, raw bytes), `RELEASE_CREDIT` (24, an encoded `PreviewCredit`) and
`RELEASE_END` (25, an encoded `PreviewEnd`), never as events. The hub opens the stream on the node's link and sends nothing on it
until the node's first `RELEASE_CREDIT`; it never sends more than the credit granted, in `RELEASE_DATA` frames of at most 16 KiB on
the link's low-priority preview queue (a command to the node goes first), then `RELEASE_END` (`bytes_from_target` the bytes sent;
`reason` `CLOSED` when the whole binary went, `EXPIRED` when the node granted no first credit within 30 s (the node's own wait for
the `ReleaseFetch` answer, so a node that gave up never keeps its place) or nothing for 60 s after one, or the stream ran 30 minutes,
`TARGET_GONE` when the file could not be read whole) and the stream's close. A node's `RELEASE_END` or close ends it before the hub
reads the next 256 KiB of the file, whatever credit is left; the 30 minutes are counted between reads, so a link that stops taking
frames but stays open holds the node's place until the link drops. The hub
streams one binary per node at a time (`update.busy`) and 8 together (`node.resource_limit`, `resource` `release_streams`); it serves
only a listed target of a kept release whose file is whole (`update.not_available` with `version`, `update.manifest` with `field`
`target`). A window never has `ReleaseList` or `ReleaseFetch` forwarded to a node. The node grants 256 KiB of credit at a time (more
as it writes half of it) into a private staging folder, ends the stream (`PROTOCOL`) on data past its credit or the entry's size, ends
it as `EXPIRED` (`node.timeout`) when it is not whole within 35 minutes (the hub's 30 and a margin), and uses the file only once its size and SHA-256 are those of its own copy of the entry, from a manifest whose SHA-256 the person signed
and which the release key it pins signed. `NodeUpdate` (165), client → hub → node, carries the release
(`version`, `channel`, `target`, `manifest_sha256`, `binary_sha256`) and the person's decision (`expires_at_ms` at most 15 minutes
ahead, a 16-byte hex `nonce`, `signer_device_id`, `signature`: ECDSA P-256 over SHA-256, 64 bytes `r || s`) over
`agora-node-update-v1`: `F(node_id) F(version) F(channel) F(target) F(manifest_sha256) F(binary_sha256) F(expires_at_ms) F(nonce)`
(`agora_protocol::node_update::signed_message`, vectors in `schema/fixtures/signing/node-update-v1.json`); it answers `empty`.
The node checks it where it runs, whether it came from the hub or the local control socket (`updates::Updates::start`): the
signature (a device it trusts and has not limited to projects, the nonce spent once), a supervisor that restarts into an update
(`AGORA_SUPERVISOR=update-v1`, else `update.supervisor_too_old`), a version newer than its own (`update.not_newer`), the channel its
policy follows (`update.channel = stable | preview`, default stable, a typo stable: else `update.channel`), its own target
(`update.manifest`, `field` `target`), a release that never failed here (`<data>/update-failed`: `update.failed_before`), one at a
time (`update.busy`); only then does it fetch into a fresh private folder under `<data>/update-staging` (an earlier update's leftovers
removed). `update.auto = off | stable | preview` (default and typo off; an unreadable policy file off) lets the node apply, on its own, the
releases of the channel it follows when it equals that channel and the node runs under a supervisor that restarts into an update
(t-645 step 4): it asks its hub's `ReleaseList` about a minute after it starts and then every 6 h (every 5 min while the hub cannot be
reached), takes the newest release whose manifest verifies under its own pin, of its channel, newer than it runs and not newer than the
hub's own version, that never failed there, once that manifest's `published_ms` is an hour old, waits up to 30 min at random, and
applies it as a signed decision would be (the same checks, fetch and swap), once per release; its progress says `by_policy`.
`NodeOnline.update_auto` and `update_auto_off` (kept in `NodeSnapshot`) say the setting and, set but doing nothing, why (`channel`,
`supervisor`, `unreadable`); the hub keeps only those words. The hub routes a window's `NodeUpdate` only from
the unscoped owner (`auth.forbidden` otherwise), only to a node that offers `node.update.v1` (it does under a supervisor that restarts
into an update: `protocol.capability_missing` otherwise), and never for a version newer than the hub's own (`update.not_available`). A node says what an update is signed for in its `NodeOnline`
(`release_target`, `update_channel`: the target it runs, and the channel it follows, empty unless it takes updates from its hub); the
hub keeps them from its latest start in `NodeSnapshot` (a word that is no target or channel is kept as nothing), and a window offers an
update only to a node that names both and offers `node.update.v1`. `NodeSnapshot.hub_local` marks, in the owner's unscoped snapshot
only, the node of the hub's own home (its `<home>/link` id and newest unrevoked certificate by serial; never its address or its own
word), set when a snapshot is sent; an owner who resumes from before the hub saw the mark change gets a snapshot rather than a replay.
Otherwise a window keeps the mark of its last snapshot (connected, resuming after the hub saw the change, or of an earlier hub process)
until its next one; the mark only orders the fleet update and words the dialog, it never decides what is updated.
The window takes that machine last in a whole-fleet update and says it shares the hub's home.
`NodeUpdateProgress` (Event 114: `node_id`, `version`, `stage` one of `downloading`, `verifying`, `restarting`, `done`, `refused`,
`put_back`, `code`, `at_ms`) says how it goes; a member's scope never gets it. The node says `downloading`, `restarting` and `refused`
while it updates; the node that starts next says `done` (it runs the release handed over) or `put_back` (its supervisor put the previous
program back and recorded the release as failed), read once from the node's own `<data>/update-pending`, written just before the swap;
a put-back is said only by a program put back that has this, and a window takes a node back online on the new version as done. Errors: the eleven `update.*` codes (error-codes.md).
What a node checks and when it applies one: ADR-0019 Amendment A.

### The hub finds releases and restarts into a new one (ADR-0019 Amendment C; t-5509, schema step)

Schema `release.proto`, additive; nothing offers the capabilities yet, so a window without them keeps today's behaviour.
- `ReleaseListResult.available` (3, `repeated ReleaseEntry`), capability `hub.releases.check.v1`: the releases the hub knows of from its
  own check of the release host (the manifest and its signature verified under the hub's pin, no programs kept) that are newer than
  every kept one and than the hub's own version (a replayed older manifest is never offered), newest first, the newest per channel.
  Owner only, as the rest of the answer; never in a node's answer. Empty from a hub without the check. The owner's `ReleaseList` also
  starts the hub's check when its last one is older than 10 minutes; that answer has what is known already, a later one what it found.
  Built (slice 2a): the hub fills it from `<hub>/releases/known/`; it offers `hub.releases.check.v1` with `ReleaseKeep` (slice 2b).
- `ReleaseKeep` (CommandRequest 212: `version`) answers `ReleaseKeepResult` (CommandOk 100: the `release` now kept), capability
  `hub.releases.check.v1`: the hub downloads and keeps a known release with the same checks as `agora hub releases add`. Built (slice
  2b): only a version in `available` (`update.not_available` otherwise, never another by name); a version kept already is answered as
  kept at once, so a window that lost the answer can ask again; one keep at a time (`update.busy`). The download runs off the
  connection's loop and the answer comes when it is kept, within 45 minutes (`update.feed_unreachable` with `status` `unreachable`
  when a file could not be fetched or past that time); a hub whose `hub-policy.toml` turns the check off (`hub.releases.check` not
  `on`, read at each request) answers `node.policy_denied` with `rule` `release_check_off`, since `off` means no request at all
  (`agora hub releases add` still keeps one by hand); a refused release answers its own code (`update.signature`, `update.manifest`, ...). Audited as `ReleaseKeep`: `sent` when it starts, finished with its answer. The hub offers
  `hub.releases.check.v1` in the unscoped owner's `Welcome` from this step.
- `HubRestart` (CommandRequest 213, empty) answers `HubRestartResult` (CommandOk 101: the `version` it restarts into, sent before it
  exits), capability `hub.restart.v1`: the hub exits with the update code 75 to `agora supervise hub`, only when the program on disk is a
  kept, verified release newer than the hub (its SHA-256 equals that manifest's for the hub's target; `update.hub_not_newer` otherwise).
  The supervisor puts the previous program back unless the new hub is up within 60 s (`update.hub_put_back`).
  Built (C3a): the hub takes it only when `agora hub run` was started by `agora supervise hub` of a release that restarts into an
  update (`AGORA_SUPERVISOR=update-v1` with the program it runs in `AGORA_PROGRAM`), and only then offers `hub.restart.v1`, in the
  unscoped owner's `Welcome`. A hub and a node take both variables out of their environment at their start, so no agent gets them, and on Unix believe
  them only beside `AGORA_SUPERVISOR_PID`, which only a supervisor sets. The check reads that program off the connection's loop (at most 60 s, `internal` with `incident_id`
  `hub-restart` past it): its size and SHA-256 must equal this machine's target in a release the hub keeps, newer than the hub, whose
  manifest verifies again under the hub's pin, and `<program>.previous` must be a regular file to put back. One at a time
  (`update.busy`); a refusal lets the next one try. The answer is sent and the audit row (`HubRestart`) written before the hub stops as
  on a stop request and ends with 75; it leaves `<home>/run/hub.update` (`version`, `sha256`, `previous`) for its supervisor, and
  writes `<home>/run/hub.version` (`version pid`) once it listens. C3 step 2 needs the hub's own node on the release first: on such a
  hub, a `NodeUpdate` newer than the hub is routed to the node of its own home (the one `hub_local` marks, by its certificate) for a
  release it keeps; decision 9's cap (`update.not_available`) holds for every other node, and on any other hub.
  Built (C3b): `agora supervise hub` sets those two variables for its hub. On the hub's end with 75 and a whole `run/hub.update` whose
  previous program is `<program>.previous` it starts the program again at once; when that hub does not write `run/hub.version` with
  the release and its own pid within 60 s, it renames `<program>.previous` back over the program, records the release as failed in the
  home's node's data folder (`<home>/data/update-failed`), and ends that node when its `run/node.version` names the release put back:
  `run/node.back` names it first (release and pid), so the node's own supervisor starts the program put back at once, and the end
  comes no sooner than 11 s after that node's start, so a node supervisor of an earlier release takes it for a crash (not a refusal)
  and starts it after its restart wait. The window reads the put-back from the hub that
  comes back: its `ReleaseListResult.hub_version` is still the old one. A stop during that wait leaves `run/hub.update.unchecked` for
  the next supervisor, as a node's.
  Built (C3c): the owner's window sends, on one confirm, `ReleaseKeep` (unless kept), the hub machine's signed `NodeUpdate`, then
  `HubRestart`, and lists every 3 s until `ReleaseListResult.hub_version` is the release; an older one is a put-back only after the
  link dropped since the answer or 120 s after it, and an answer lost as the hub exits (`node.offline`) is the restart. Then the
  other machines get their usual `NodeUpdate`s, one at a time (ADR-0019 Amendment C).
- Both commands are the hub's own: never forwarded to a node (`protocol.invalid_message`, `field` `command`, from the routing; a
  request that names a node, `field` `target_node`), only from the unscoped owner (`auth.forbidden` with `action` `release.keep` or
  `hub.restart` otherwise), audited, with no device signature: what a machine runs is still its own signed `NodeUpdate`. A hub not
  under such a supervisor answers the owner's `HubRestart` with `protocol.capability_missing` and the capability (and `ReleaseKeep` on
  a hub started without the keeper, as in tests).
- Codes: `update.feed_unreachable` (`status`), `update.hub_not_newer` (`version`), `update.hub_put_back` (`version`).
- Fixtures: `schema/fixtures/one-click-update/` (the four arms and `available`), and the four new messages in `schema/fixtures/v1/`.

### Restart without an update (ADR-0019 Amendment D, t-6172)

Schema step built, `NodeRestart`'s node step with the hub's relay, `HubRestartPlain`'s hub step and the supervisor's marker (t-6297).
- `NodeRestart` (CommandRequest 220: `expires_at_ms`, `nonce`, `signer_device_id`, `signature`), client → hub → node, answered `empty`:
  the owner's decision to restart a machine's Agora into the program it runs. A trusted device signs `agora-node-restart-v1`:
  `F(node_id) F(expires_at_ms) F(nonce)` (`agora_protocol::node_restart::signed_message`, vectors in
  `schema/fixtures/signing/node-restart-v1.json`), ECDSA P-256 over SHA-256, 64 bytes `r || s`; the expiry at most 5 minutes ahead,
  the nonce 32 lowercase hex. From the node step the node checks it where it runs: a device it trusts and has not limited to projects,
  the nonce spent once, its policy `node.restart = on | off` (default on, a typo or an unreadable file off: `node.policy_denied`,
  `rule` `restart_off`), a supervisor that restarts it (`update.supervisor_too_old`), no update or restart under way (`update.busy`),
  and at least 2 minutes since its own start (`node.restart_too_soon`, `retry_after_s`), in that order after the signature. It offers
  `node.restart.v1` only while the supervisor and the policy allow it (the policy read at each dial and again at each restart). It
  answers `empty`, writes the restart marker `run/node.restart` (its pid) and stops cleanly with the update code 75, as an update's
  restart without the swap; no progress event: the window sees the link drop and the machine come back with a new run. The local
  control socket takes the same signed command. The hub relays it from the unscoped owner only (`auth.forbidden` otherwise, a device
  limited to projects included) and only to a node that offers `node.restart.v1` (`protocol.capability_missing`, `capability`
  `node.restart.v1`), and publishes the word to windows.
- `HubRestartPlain` (CommandRequest 221, empty) answers `HubRestartResult` (CommandOk 101, the version it restarts into): the hub
  restarts into the program it runs under `agora supervise hub`, without `HubRestart`'s guard. The hub's own command, never forwarded,
  from the unscoped owner only (`auth.forbidden`, `action` `hub.restart_plain`, otherwise), audited, one at a time with `HubRestart`
  (`update.busy`), not within 2 minutes of the hub's start (`node.restart_too_soon`, `retry_after_s`). Capability `hub.restart.plain.v1`,
  in that owner's `Welcome` only from a hub under `agora supervise hub` of a release that restarts it (the same condition as
  `hub.restart.v1`); any other hub answers `protocol.capability_missing`. Answered, the hub writes `run/hub.restart` (its pid) and
  stops cleanly with the update code 75; the version in the answer is its own. A ready restart (of either command) goes ahead though its
  answer could not be sent or the window's connection ended while the hub checked, and a refused one frees the next (t-6439).
- `agora supervise` reads a restart marker (`run/node.restart`, `run/hub.restart`, holding the pid that wrote it) only after an exit
  with the update code 75 from that pid, and starts the same program again at once, not counted as a crash.
- Code: `node.restart_too_soon` (`retry_after_s`). Fixtures: `schema/fixtures/restart-rename/` and the new messages in
  `schema/fixtures/v1/`.

### A machine's display name (ADR-0073 Amendment A, t-6196)

Schema step and the hub step built (t-6196): the hub offers `node.rename.v1` to its unscoped owner's window, keeps the latest name per
machine in its view (`NodeView.display_name`) and says it in every `NodeSnapshot` of a window that sees the machine; the same name
again writes nothing. `agora hub machines rename ID "Name"` sends the command to the running hub from its folder (`""` clears it), and
`agora hub machines` prints the name beside the id.
- `NodeRename` (CommandRequest 222: `node_id`, `display_name`), answered `empty` by the hub itself (never forwarded; no `target_node`,
  `protocol.invalid_message` otherwise), from the unscoped owner only (`auth.forbidden` otherwise), audited. The name is trimmed, at
  most 64 characters, without control or hidden characters (`protocol.invalid_message`, `field` `display_name`); empty clears it.
  `node.unknown` for a machine the hub never saw or one forgotten. The id never changes. Audited as `node.rename` with its outcome.
- `NodeRenamed` (Event 135: `node_id`, `display_name`), hub only (refused from a node), seen by whoever sees that machine; the
  latest is `NodeSnapshot.display_name` (30). `NodeForgotten` drops it.
- A window shows a machine by its display name, else its host name, else its id, with the host name and id beside it wherever a machine
  is chosen or acted on.

### Images for agents (ADR-0199, t-11671)

The node and hub negotiate `agent.attach.v1` (t-11700, t-11788). The messages are in `schema/agora/v1/attach.proto`.
- `AgentAttach` (CommandRequest 238: `agent_id`, `attachment_id` of 16 random bytes the window chose, `mime` as a hint only, `index` and `total`
  chunks (at most 16), the image's whole `size` (at most 8 MiB) and `data` of at most 512 KiB), one command per chunk in order, under
  `agent.attach.v1`; routed to the agent's node like `AgentPrompt`, and gated as typing (a `signed_commands` node needs the typing grant; a
  device limited to projects may send it for its own projects' agents). An exact retry of a chunk is safe.
- The answer, `CommandOk.agent_attach` (114, `AgentAttachResult`): `complete` false until the last chunk was taken and the image passed the
  node's checks; then `name`, `path` (on the agent's machine, for a terminal pane to type as quoted text) and `size`. The node decides by the
  leading bytes (PNG, JPEG, GIF or WebP, never SVG), the folder (`<data>/attachments/<agent>/`) and the name; at most 8 MiB an image,
  6 images a message, 32 MiB held per agent. To bound tiny files and partial buffers the node also limits each agent to 64
  completed files and 16 concurrent incomplete uploads (`attach.too_many` with that limit). Inactive uploads expire after five
  minutes when space is needed. A terminal upload whose path cannot be safely quoted returns `protocol.invalid_message` (field `path`).
- `AgentPrompt.attachment_ids` (3, at most 6 of the 16-byte ids): the images that go with the prompt's text, for an agent that takes content
  blocks (ACP `promptCapabilities.image`) or, if it does not, as their paths in the text. A node without the capability ignores the field.
- A message of images with no words (ADR-0199 Amendment B): a node that offers `chat.images_only.v1` (always with `agent.attach.v1`) takes an
  `AgentPrompt` whose `text` is empty and whose `attachment_ids` name one image or more; its person's entry has empty `text` and its
  `attachments`. The hub sends such a prompt only to a node that offers both (`protocol.capability_missing` naming the one it lacks otherwise), and a window
  lets Send go with images and no words only for an agent on such a node. A prompt with neither text nor images is never valid. An
  out-of-date client draws such an entry as an empty message until it is updated; the hub cannot hold it back (it relays the conversation's
  frames without decoding them).
- Faults, by the codes that exist: a chunk out of order, a repeated index with other facts, a changed `total`, `size` or `mime`, a bad
  `attachment_id` length, an index at or past `total`, or chunk lengths that do not add up to `size` is `protocol.invalid_message` (`field`);
  an agent that does not exist or has ended is `agent.not_found`. New codes: `attach.too_large` (`limit` in MiB), `attach.too_many`
  (`limit`), `attach.type_unsupported`, and `attach.unknown` (an id in `AgentPrompt.attachment_ids` with no finished upload held), see
  error-codes.md. The node also checks `size <= 8 MiB`, `total <= 16` and that `total * 512 KiB >= size`.
- The node gates uploads as typing under ADR-0041 Amendment A. It replays the last accepted chunk's reply for an exact retry
  and cancels an incomplete upload on an invalid continuation. Prompt ids belong to one live run and are consumed together on
  submission. The files remain readable until the agent ends, but for one case: an image whose bytes the agent's adapter took itself
  (`prompt_images`) is removed, and its room freed, when the turn it went with ended with the agent's own answer. A turn that failed,
  stopped, was cancelled or lost its adapter keeps its images, and so does every agent that was given paths. A late repeat of a removed
  image's last chunk is answered as before and writes nothing. A confined agent reads its own folder.
  On startup the node removes folders of ended agents and counts files kept by surviving agents against their limit.
  Upload state lives in memory. The local `attachments.log` records time, outcome, agent id and byte count. It rotates at 1 MiB
  and retains one previous file. No prompt, path, image data or client MIME hint is logged.
- A person's chat entry names the images sent with it (ADR-0199 Amendment A; a node fills it from the node step on, 2026-12-20): `ChatEntry.attachments`
  (22, `ChatAttachment`: `attachment_id` the 16-byte upload id, `mime` the node's sniffed type `image/png`, `image/jpeg`, `image/gif` or
  `image/webp`, `size` in bytes as the node stored it), on a `CHAT_ROLE_USER` text entry or its queued form only, at most 6, in the prompt's
  order, only once the prompt was given (the entry is replaced in place with them, ADR-0090), never for a prompt taken back. No path or file
  name. No capability: an older node leaves it empty and an older client ignores it; the text is never empty because of it, except from a node that offers `chat.images_only.v1` (above). The node keeps it with the entry (ring and transcript file) and, reading the file back, keeps at most 6 well-formed
  ones on a user text entry. The hub relays it inside the conversation's frames without decoding them. A window draws its own copy of an image
  it uploaded (memory only, by id) and elsewhere a placeholder with the type and size; it applies the same bounds before drawing. An
  id in a conversation is already consumed (`attach.unknown` if named again); a viewer cannot prompt. Reading one by id: "The agent's own pictures".
- How a kind takes an image (ADR-0199 decision 5, the manifest's `[paste]`, docs/specs/agent-manifest.md): `AgentKind.paste_image` (17:
  `path`, `acp`, `none`, or empty when the manifest says nothing or the node is older) and `paste_image_prefix` (18: typed before a
  `path`'s quoted path, at most 8 characters of `[A-Za-z0-9@#/._-]`). No capability: an empty answer means "not said", which a window reads
  as `none` (a kind without `[paste]` reports `acp` when it launches structured, else nothing), and a window drops a prefix that fails that
  rule. `path` applies only to a pane of a terminal agent of the kind, never to a shell.
- The hub advertises the capability in the owner's and members' `Welcome` and publishes it for each machine whose current link
  negotiated it. A window checks both. The hub checks the same project and machine as for a prompt. Viewers cannot send either
  command. On a link without the capability, the hub refuses both a chunk and a prompt with image ids with
  `protocol.capability_missing`. A plain prompt still works. The hub forwards the ids in order and returns the path only to the
  asking window. An offline machine gets no queued upload. The audit action adds only the chunk byte count
  (`AgentAttach[bytes=N]`) or the number of images in a prompt (`AgentPrompt[images=N]`).

### Pausing all agents before a restart (ADR-0210)

The node and the hub agree on `agents.pause.v1`, and the hub publishes it to windows, which offer a pause only there. The messages are in `schema/agora/v1/pause.proto`, the two signed ones in
`commands.proto`. The machine is the request's `target_node`; the hub sends the four commands only to a node that offers the capability.
- `AgentsPausePreview` (CommandRequest 240: `project_id`, empty for the whole machine) changes nothing and is answered by
  `CommandOk.agents_pause_preview` (116): a row per agent (whether its conversation can be continued, whether it is a plain terminal, its
  jobs, the prompts that wait in its queue, its helpers on other machines), `starts_by_itself`, the machine's setting `after_restart`, and
  `go_on_refused` (empty, `policy` or `restart_unknown`).
- `AgentsPause` (241: `pause_id` chosen by the asker, `project_id`, `message` and `off_message` of 1 to 4096 bytes each, `wait_ms` of at
  most two hours, `after_restart`, `save_setting`, `authorization`), `AgentsPauseChange` (242: `pause_id`, wait longer with `wait_ms`, stop
  now, or cancel; not signed) and `AgentsResume` (243: `pause_id`, or empty for every paused agent of `project_id` or of the machine;
  `authorization`) are answered by `CommandOk.agents_pause` (117), the pause as it is now. The same `pause_id` sent again is one pause.
- `AgentsPauseChanged` (Event 149, gated): the whole pause each time its phase or a row becomes another: `pause_id`, `project_id`, `phase`,
  `ends_at_ms`, `after_restart`, `person_id` and at most 512 rows (`agent_id`, `state`, `code`). `NodeSnapshot.agents_pause` (38) holds at
  most 8: the open ones and the finished ones whose agents still wait. `person_name` is the display name of `person_id`: a node leaves it
  empty, and the hub drops what a node sends there before it stores the event, and fills it itself, from its list of people, in the event,
  the snapshot and the answer that go to the owner's window. A person limited to projects gets neither the id nor the name.
- `AgentExited.paused` (5) and `pause_id` (6) say that a pause stopped the agent. A hub or window that does not know them shows an agent
  stopped on request, with Resume. `AgentSnapshot.paused_at_ms`, `pause_id` and `pause_code` (75 to 77) are cleared by its next
  `AgentStarted`.
- **Signed bytes** (routed path only; `F(x)` is the byte length, `:`, `x`): `agora-agents-pause-v1`, NUL, `F(node_id) F(pause_id)
  F(project_id) F(message_sha256) F(off_message_sha256) F(wait_ms) F(after_restart) F(save_setting) F(nonce) F(expires_at_ms)`, the hashes
  as their 32 bytes, `after_restart` as its number (0 the machine's setting, 1 wait, 2 go on), the bool as `1` or `0`;
  `agora-agents-resume-v1`, NUL, `F(node_id) F(pause_id) F(project_id) F(nonce) F(expires_at_ms)`. Vectors:
  `schema/fixtures/signing/agents-pause-v1.json` and `agents-resume-v1.json`.

- **On the node.** A request that no node carries out (an empty or too long text, a wait of 0 or over two hours, a setting to keep that says
  nothing, another `pause_id` than 1 to 64 letters, digits and `-`) is refused before its nonce is spent and before anyone is told. A device limited to projects must
  name one of them and is refused `save_setting` (`auth.forbidden`): that setting holds for every later pause of the machine, so a window
  does not offer it to such a device. Resume all of a project brings back whom a pause of that project stops: its agents and their helpers,
  in whatever project those are. Its answer names only them. The `pause_id` of another pause, sent for another scope, is
  `agent.pause_open`. `person_id` is a device's id where the node knows no more: a window shows that person's name or "somebody", never
  the id. Waiting longer is not signed, so a pause is open for at most 12 hours in all and then ends as one that nobody
  answered. `person_id` is `owner` for the owner's own devices and the machine's socket; for another device the node knows only the device.
  Changes are looked for once a second. A resync says each pause again, with the last 8 that ended. A node that stops itself sends no last
  state. With `after_restart` go on, the agents come back by themselves at the first start of the node after a restart of the machine, each
  tried once; one that is refused waits for a person with its `pause_code`. A Resume all without a `pause_id` that finds several pauses is answered by one state without a `pause_id`, with the rows of all.
- **On the hub.** It keeps each machine's pauses as that machine said them last, at most 8 and 64 KiB for one machine, until a pause is
  cancelled, unanswered or done. All of a machine's are dropped when its `NodeOnline` comes, before it says them again. A pause on a link
  that did not agree on the capability, or not in the shape a node sends, is stored blank. A window hears in `person_id` the person whose
  device asked, as the hub knows it then, `owner`, or nothing: never a device's id. **A person limited to projects** pauses and resumes
  a project they hold on that machine, and changes a pause of such a project; never the whole machine, and never the machine's setting. Of
  every pause they get, in the snapshot, the events and the answers alike, only the rows of agents they see, the `project_id` only when it
  is theirs, and no `person_id`; a pause with nothing of theirs is not sent, but one that was sent is followed to its end, then
  without rows. The preview names helpers on other machines only when they see
  them.
- **What a paused agent holds.** On a board shared between machines it keeps its tasks for 7 days, over restarts of its machine and of the hub,
  and its next run on that machine goes on with them. Its locks end 2 hours after the hub heard of the stop, whatever end they had, and
  keep their ids. A stop that does not say `paused` gives both back, as before. On a machine's own boards the node keeps both the same way; there
  the locks end with the node's process too.

Errors: `agent.pausing`, `agent.pause_open`, `agent.pause_gone`, `node.resource_limit` (`paused_agents`, `pauses`), `node.policy_denied`
(`resume.after_pause`; `pause.authorization` on a node that trusts no device). Fixtures: `schema/fixtures/agents-pause/`.

### The schema step of 2026-12-25

Schema step built; a capability is stated from its own build step on (`mesh.unread_box.v1` is), and each part's own section says more once it is built. The table, with who
writes and reads each part and what an older version does: [the supplement](../reviews/2026-12-25-schema-step-supplement.md).
- **Why mail waits, and that a turn began.** `AgentUnreadChanged.box` (8: text in the agent's box, or a terminal too narrow; t-14604, with
  `mesh.unread_box.v1`; built, see "What stands in the way" below) and `wake_turn` (7; ADR-0190 Amendment E, with `mesh.wake_turn.v1`); the last ones are `AgentSnapshot.unread_box`
  (78) and `unread_wake_turn` (74). A link that did not agree gets the count without them (`gated_events.rs`).
- **Kept through a restart** (ADR-0202 part 3): `kept` is `YES`, `NO` or not known, in `AgentStarted` (44), `AgentInterrupted` (15) and
  `AgentSnapshot` (79).
- **Jobs.** `JobChanged.reason` (15) is `job_status`'s word and `memory_cap_bytes` (16) the cap, absent when there is none or it is not known
  (t-13310). The node says both; the hub clears a word it does not know, and figures a node put there. `JobResources` (Event 151, gated by `job.resources.v1`; t-12005) says what a running job uses; the hub puts the latest into
  `JobChanged.resources` (17), in a snapshot only.
- **What confinement really closes on a machine.** `confinement_sockets` (`full`, `abstract_only`, `none`; ADR-0083 Amendment B) and
  `confinement_offline` (`full`, `no_ip`, `none`; t-10728) in `NodeOnline` (17, 18) and `NodeSnapshot` (37, 39). Empty is not known.
  They come from the answers a start asks, so `none` for `confinement_offline` means that an offline start is refused there. Both are empty
  where no agent can be confined, and `confinement_sockets` always on Windows. The hub keeps only these words, from the node's latest start
  (`agora_protocol::machine_confinement_kept`), and every window that sees the machine gets them. They are the machine's, not a run's: a
  window only takes away from an agent's label with them and never adds: "no internet" for "no network" at `no_ip`, and a tooltip that this
  protects against mistakes, not against an agent that tries to get out, at `abstract_only` and `none`.
- **A standby's readiness** (t-13685): `StandbyReadyChanged` (Event 150, gated by `hub.standby_ready.v1`), kept in `NodeSnapshot.standby_ready`
  (40). The owner's full window only. Built (node and hub; the window's part follows): the node of a machine that has the standby role, or
  whose standby runs, looks every 30 s at what `agora status` looks at, and says a change, and the same answer again after an hour. `YES` is
  where `agora status` says ready, whatever the copy lacks; an empty reason with `NO` is a copy it is not sure of; `UNSPECIFIED` says the
  machine is no standby any more. The hub keeps the machine's own word only, a reason only with `NO` and only as `[a-z_]` of at most 64
  bytes, keeps it while the machine is offline, and clears it at each new link, where the node says it again. In a snapshot it is given out
  only while the machine's standby grant holds. The event is passed on as the machine said it, so a window shows it only beside a grant.
- **Why an SSH machine is offline** (ADR-0032): `SshTunnelChanged` (Event 152), the hub's own word, sent only for a tunnel whose name is the machine's id and refused from a node; kept in
  `NodeSnapshot.ssh_tunnel` (41). The owner's full window only. Built (hub; the window's part follows): said once for a reason, however often
  the tunnel fails for it, so `retry_at_ms` is of the first try and says nothing once it is past; taken back when the tunnel is up, when the
  machine connects (the link's own event says that), and at the start of a hub that no longer holds the tunnel.
- **Browsers in the snapshot** (t-11594): `AgentSnapshot.browsers` (80), at most 4, from a hub that states `browser.seen.kept.v1`. The hub
  keeps them now (one row for each `browser_id`, plain ids of at most 64 bytes; gone with `BrowserGone`, the agent's process and a start of
  its node) and shows them as the events: to an owner and to the person who started the agent. A node that agreed on the capability says a
  browser again only after a start or an announcement, not every 5 minutes, and not after a lost link. A window lets go of them at those same
  events, never when the machine goes offline, and shows none of a machine that is away.
- **The public name of a proxy** (ADR-0067 Amendment B): `RemoteProxy` (CommandRequest 244) and `RemoteProxyResult` (CommandOk 119), under
  `remote.proxy.v1`, the unscoped owner's, for the node on the hub's machine. **Signed bytes** (ES256, 64 bytes): `agora-remote-proxy-v1`, NUL,
  `F(node_id) F(signer_device_id) F(operation) F(header) F(host) F(expires_at_ms) F(nonce)`, `operation` as `proxy-on` or `proxy-off`, the nonce
  as 32 lowercase hex characters. Vectors: `schema/fixtures/signing/remote-proxy-v1.json`.
  Built for the node and the hub (t-15510; the window follows; the hub says `proxyFromWindow` in `GET /api/reach`). The node offers it where `agora` on the hub's machine installed the runner and
  `remote.from_window` is not `off`, and checks as for A3: a trusted, unlimited device, its own id, at most 5 minutes ahead, a nonce once
  (also after a restart), the header and name lowercase ASCII of at most 64 and 253 bytes. It writes `remote.proxy <device> by=<op> accepted`
  in `remote-access.log` before the change; a `proxy-on` whose line cannot be written is refused `remote.log_unsaved`, a `proxy-off` goes on.
  Under `<hub dir>/remote-proxy.lock`, which `agora remote proxy`, `agora remote off` and `agora password clear` (its check and its
  clear) also take; a change that holds it for 10 s makes the others `remote.proxy_busy`, while a lock file that cannot be made at all
  stops only the opening ones (`proxy-on`, `agora remote proxy`, `agora password clear`): `proxy-off` and `agora remote off` close
  without it. `proxy-on` needs a public name and a
  header as the command line takes them, the screen password and no record at all, then writes exactly that header and that one name;
  `proxy-off` is done when there is no record and removes only `remote-proxy` when it is exactly that header and name alone. Refusals in
  `RemoteProxyResult.refusal`: `remote.proxy_header_invalid`, `remote.proxy_host_invalid`, `remote.password_required`,
  `remote.proxy_present`, `remote.proxy_changed`, `remote.proxy_busy`, `remote.log_unsaved`, `remote.failed`.
- **The members of a takeover group** (t-3558): `ReplicaMembers`, kind 18 on a replication connection only, where both agreed on
  `hub.replica.members.v1`. An address is a hint, never proof of a machine. Built: the hub remembers, while it runs, where each standby's
  replication connection last came from (not one over loopback or through the owner's proxy) and tells every other standby whose grant holds,
  whole again when that changes; in the first minute after its start it says nothing, for a list of the few that are back would replace a whole
  one. The standby keeps the list beside its copy (`members`, a line `NODE IP...` for each; only addresses that can be asked), and it goes when
  the copy is deleted or set aside; where a copy stays after a takeover, the list stays unread. A candidate's round then also sends its request
  to each listed member there, on 7446. The answer counts by the same rules as any other.
- **A flow run's note and its check's output apart** (t-13522): `TaskFlowRun.note` (8) and `check_output` (9); `last_note` keeps both in one.

Errors: `mesh.inbox_full`, `board.not_saved`. Fixtures: `schema/fixtures/decisions-1225/`.

### The schema step of 2026-12-29

Schema step built; nobody states one of its capabilities yet, and each part's own section says more once it is built. The table, with who
writes and reads each part and what an older version does: [the supplement](../reviews/2026-12-29-schema-step-supplement.md).
- **A Return with words** (ADR-0125 Amendment E): `TaskReviewDecide.return_note` (5) and `LocalTaskReviewDecide.return_note` (6), at most 1,024 bytes
  of UTF-8, no control character but a line break, only with a Return (`protocol.invalid_message`, `field: return_note`), under
  `board.review_note.v1`, which the board's writer states. A writer that does not state it takes no decision with words
  (`protocol.capability_missing`): they are never dropped in silence. For a node's own board the signature covers them, see "Node-local Review".
  They are kept with the returned report, in `TaskReview.return_note` (8, added 2026-12-30), under the same bounds and only while its state is
  `RETURNED`; a newer report takes their place. Untrusted text, never in a log; who may not read the report's text gets it empty. An older
  release leaves the field out when it writes the report again: only the words are gone. A `task_claim` of that card says them in its
  answer as `returned_note`. To a machine that did not offer `board.review_note.v1` the answer to a give has them where that machine's prompt
  already shows a card's earlier text: `flow_given_back` for a flow's give, `earlier_note` for another, unless a newer text stands there.
  The hub states the capability to its windows and agrees on it since then; a machine offers it with its own step.
- **The agent's own pictures** (ADR-0199 Amendment C): `AgentImageRead` (CommandRequest 245: `agent_id`, the 16-byte `attachment_id`, the piece's
  `index` from 0), under `chat.image_read.v1`, answered by `CommandOk.agent_image_read` (120, `AgentImageReadResult`: `mime`, `size`, `total`,
  `data` of at most 512 KiB). The hub sends it only to a node that offers the capability. An id that is not held, no longer held or of
  another agent's conversation is `attach.unknown`, the three told apart nowhere. An `index` past the last piece, or an id not of 16 bytes, is
  `protocol.invalid_message` (`field`). Who may read the conversation may ask, a viewer too; on the node it counts as `chat.history` for the
  policy. A connection has one read open at a time (`node.resource_limit`, `resource` `requests`, `limit` 1). The node keeps a copy of each
  picture a chat agent is given in `<data>/chat-images/<agent>/<id>`: at most 64 MiB an agent, 512 MiB a machine, 1024 an agent and 30 days, the
  oldest go first; `chat.history_days` shortens it for an agent that ended, `chat.history_max_bytes = 0` keeps none, and they go with the
  agent when it leaves the list and with `agora history purge`. The copy is made before the message goes and stays only once the message was
  given to the agent: refused, cancelled while it waited or given up, it is removed, and one whose node ended between goes at the next start.
  While the message waits, those who see it can read the copy, and it counts into the bounds. Room is made when a copy is written, so in a full
  store a message that is then refused can have let the oldest pictures go; copies that wait never go for another, and when they alone fill
  the bound a new one is not made (the message goes all the same). The type is the node's, by the leading bytes. From such a node `ChatEntry.attachments` may stand on an
  agent's entry too.
- **What a card reviews, in the change** (ADR-0155 Amendment C): `TaskChanged.reviews` (8), as `TaskSnapshot.reviews`, and for a machine's
  own board `LocalTaskBoardRow.reviews` (13), an id of that board. No capability.
- **One card of a shared project's flow stopped** (ADR-0169 Amendment H): no field, `FlowStop.task_id` exists; `flow.stop_task.v1` says that a node
  reads it there, and the hub relays such a Stop to no other node.
- **A prompt that never reached the agent** (ADR-0169 Amendment I): `DISPATCH_FAILURE_REASON_NOT_DELIVERED` (5), said by a node only to a hub
  that states `task.not_delivered.v1`. A reader that does not know it shows the general line.
- **A character or emoji for an agent** (ADR-0140 Amendment A): the key `agent_looks` of a person's own settings. Built in the hub (t-17358).

Fixtures: `schema/fixtures/decisions-1229/`, `schema/fixtures/user-settings/`.

### What each agent uses, and the jobs Agora runs (ADR-0197, t-11275)

Schema step built (t-11275); a node offers `agent.resources.v1` from the measurement step on (it reads its agents every 10 s, says what moved (and each agent at least once a minute) only to a hub that agreed, and says every agent again when a link starts agreeing; its `machine_load` mesh tool answers from the same readings; an agent in a scope of its own is read from its cgroup, whose memory counts its page cache too, any other from its process tree's resident memory), and the hub agrees from its hub step on: it keeps a running agent's last reading in `AgentSnapshot.resources` (a CPU share over all the machine's CPUs is refused whole; more than 3 children, a child's name over 64 bytes or not plain, or a child's share over 1000 drop the children and keep the figures), clears it with the agent's process, and scopes it as the agent (a window that does not see the agent gets none of it); the hub accepts `job.v1` (t-11805) and publishes it only for machines that negotiate it. The node runner step follows. The messages are in `schema/agora/v1/jobs.proto`; both event arms are gated (`gated_events.rs`).
- `AgentResources` (Event 146: `agent_id`, `cpu_permille` of all the machine's CPU, `memory_bytes`, `memory_peak_bytes`, `processes`,
  `outliving`, at most 3 `children` with the program's `name`, `age_s` and `cpu_permille`, and `at_ms`), a node's own for its running
  agents, under `agent.resources.v1`, sent when a figure moves (at most once every 10 s per agent) and at least once a minute while it runs.
  The latest is `AgentSnapshot.resources` (70), cleared when the agent stops. A child's name is untrusted text and never carries arguments.
  Zero is "not measured".
- `JobChanged` (Event 147: `job_id` of 16 bytes, `agent_id`, `job_class`, `exclusive`, `state`, while waiting its `position` and
  `waits_for`, the `submitted_ms`, `started_ms` and `ended_ms`, a finished job's `exit`, `memory_peak_bytes` and `cpu_ms`, and the agent's
  `note`), under `job.v1`, each time a job changes state; never its command line or output. `NodeSnapshot.jobs` (36) holds every
  waiting and running job and the last 20 that ended on that machine, scoped as each job's agent. The hub takes an unnegotiated
  or malformed report as a blank event. It checks the id lengths, the local agent id, enum values and a visible note of at most
  200 bytes. The view keeps at most 64 waiting jobs per machine, four per agent and 1,024 active jobs per machine in total.
  A job id stays with one agent. A new `NodeOnline` clears the machine's jobs for the runner to announce the recovered queue
  again. Merely reconnecting the link keeps them. The hub checkpoint format is 8. An older checkpoint triggers a full replay.
- `JobCancel` (CommandRequest 236: `node_id`, `job_id`), the owner's, routed by the hub to that node only where it offers `job.v1`
  (`protocol.capability_missing` otherwise), answered `empty`. Not signed: it only narrows, as `AgentStop`. `job.unknown` for a job the
  node does not have or that already ended.
- `JobTailRead` (CommandRequest 237: `node_id`, `job_id`) answered by `CommandOk.job_tail` (113): `JobTailReadResult` with the last
  4 KiB of the job's output (`tail`, the node's secret values replaced, untrusted text) and whether older output was dropped (`cut`). The
  unrestricted owner, or a person whose grant holds the job's project on that machine, including a viewer. The hub rechecks
  the project, agent run and job on a scoped answer and refuses it if the binding changed. It cuts a long tail to its last
  4 KiB on a UTF-8 boundary. Both job commands must name their target machine and a 16-byte id, and require `job.v1` there.
  The audit row names the machine and, when known, the job's agent and project. The tail stays out of the audit and event log.
- Error codes `job.limit`, `job.unknown`, `job.not_yours`, `job.refused` (error-codes.md). The agents' own side is mesh tools
  (`job_submit`, `job_status`, `job_wait`, `job_cancel`; mesh-tools.md once the runner is built).

## Helpers on another machine (ADR-0119)

Capability `mesh.spawn.remote`, named in the schema; no node or hub offers it until ADR-0119's build steps 2 to 4, and both refuse the
four requests below with `protocol.capability_missing` (`capability = mesh.spawn.remote`) until then. Everything is additive.

- **Requests** (`CommandRequest` arms, each only from a node's connection; the hub writes `origin`, and `from_node` on a result, from the
  connection's certificate whatever the node sent): `HelperStart` (122: `start_id` 16 random bytes, `target_node`, `kind`, `folder` a
  full path on the target, `prompt`, `worktree`, `settings`, `launch_options`, the asking `from_agent`, `from_run_id` and `from_agent_kind`, `origin`, and
  the asker's `depth` and the chain's `root_node`, `root_agent`, `root_run_id`. The asking node sends its recorded depth. The hub
  carries the greater of that floor and its own recorded depth (0 if it has no record). The hub alone writes the root from its own
  record of the cross-machine starts it carried. After a hub restart every asker is its own root, so previous chain grants stop
  matching their helpers), `HelperStartResult` (123: `start_id`, `to_node`, the helper's
  `agent_id` and `terminal_id`, or `error`; `from_node`), `HelperFollow` (124: `agent_id`, `from_agent`, `from_run_id`, `origin`,
  `wait_state`, `wait_ms` at most 20000, `lines` at most 200) and `HelperRelease` (125: `from_agent`, `from_run_id`, `start_id` (empty:
  the asker is gone), `stop_helpers`, `origin`).
- **Results** (`CommandOk` arms): `HelperStartAccepted` (41: `approval_id`, `ttl_ms`; `granted` with `grant_id` when a standing grant
  covered the start and no card was raised) and `HelperFollowResult` (42: `state`, `lines`, `source`).
- **The approval** has the action `agent.start.remote` (never `agent.start`, so an older window never shows it as a local start). A
  decision is `ApprovalResolve` with `helper_grant` 0 and `helpers_may_start` false (their published meanings are a local start's), and,
  for a standing grant, `remote_grant` (field 8, `RemoteGrant`: `max_running` 1..20, `any_kind`, `below_folder`, `chain`, `until_ms` at
  most 24 hours after the decision, 0 meaning 24 hours). It is signed over:

  ```
  agora-approval-start-v4 NUL F(node_id) F(origin_node) F(origin_agent) F(approval_id) F(verdict) F(settings) F(launch_options)
    F(grant_max_running) F(grant_any_kind) F(grant_below_folder) F(grant_chain) F(grant_until_ms) F(sha256(detail))
  ```

  where F(x) is the decimal byte length of x, `:`, then x; `settings` and `launch_options` written as in v3; the verdict and the flags
  `0`/`1`; numbers in decimal; with no grant every grant field `0`. The kind, folder and asker a grant covers are the target's own
  rendered request, never taken from the decision. A start with an option that skips permissions is never granted. A denial (verdict
  `0`) carries an all-zero grant, and a grant on any action other than `agent.start.remote` is refused, both with
  `approval.signature_invalid`. The target judges `until_ms` by its own clock when it verifies the decision: the grant ends at
  `now + 24 h` for `0`, else at `min(until_ms, now + 24 h)` (a value a little over 24 hours, from clock skew between the device and
  the target, is clamped, not refused), and an `until_ms` already past is refused. A decision is single-use and valid only while its
  card waits, so "the decision" is the moment the target verifies it. Vectors:
  `schema/fixtures/signing/approval-start-v4.json` (checked by `crates/agora-protocol/tests/approval_start_v4_signing.rs`).
- **Events and the snapshot**: `AgentStarted.grant_id` (32: the grant a start ran under), and `parent_node_id` and
  `parent_node_agent_id` on `AgentStarted` (33, 34), `AgentInterrupted` (11, 12) and the client `AgentSnapshot` (47, 48): a helper from
  another machine names its parent there and keeps `parent_agent_id` empty, so an older hub or window shows it at the top level, never
  under an unrelated local agent.
- **Grants**: a remote grant is listed in `GrantListResult.remote_grants` (2, `RemoteGrantInfo`: its id, signer, `origin_node`,
  `origin_agent`, root, kind, folder, the flags, `max_running`, `running`, `starts_this_hour`, `until_ms`), apart from `grants`, so a
  window from before it never reads one as a used-up local grant; `GrantRevoke` with its id ends it.
- **Error code**: `mesh.remote_helpers_off` (no parameters): a hub with members carries these starts only when its owner turned
  `remote_helpers` on (`agora hub remote-helpers on|off|status`; a solo hub carries them without it).
- **The hub** carries the four requests only between machines that both agreed on `mesh.spawn.remote`; it writes `origin` (every
  request), the chain's `depth` and root (a start, from its own record of the starts it carried) and `from_node` (a result), forwards a
  `HelperStartResult` only for a start it carried to that machine and only to the machine that asked (its `to_node` must be the
  recorded origin), and limits each asking machine to 12 starts a minute and 8 waiting for their first answer (`mesh.rate_limited`).
  A helper joins the asker's chain only when the hub sees its own `AgentStarted` start it new on the target, naming exactly the parent
  the carried start named, so a target cannot bring its other agents into someone's chain. `HelperFollow` and `HelperRelease` name
  their target in the envelope's `target_node`. Audit rows: `agent.start.remote.asked` and `.released` (`who` is the asking machine),
  `agent.start.remote.result` (`who` is the target that answered).

## Shared skills and MCP servers (ADR-0122)

The hub keeps the items and offers `share.items` (ADR-0122 step 2); a node offers it while its policy gives shared items (`share.items`,
default on) and asks, on its own connection, `ShareItemList` (names, versions and scopes, never content, and never what other machines
refused) and `ShareItemGet`; a node refuses the commands from a client.
Publish, remove and list are the owner's alone; the hub checks each word as a node will (the owner's unrevoked device, the content
hash, the rules in `agora_protocol::share`, a newer `issued_ms` than the word it replaces and at most 5 minutes ahead, at most 64 live
items) and keeps the newest word per name (a removal too); `ShareItemGet` answers a node with that word. What is signed must read as
it is: the hub and every node refuse an item with a hidden character (`agora_core::text::is_hidden`: invisible and
direction-changing characters) or a control character in any one-line text (a program, an argument, a name or value, an address,
a path: a line break or a tab too), or one other than a line break or a tab in a description or a skill's file
(`agora_protocol::share::check_item_shown`), and the window refuses it before signing. A skill's name and each part of its file
paths must be written as themselves on every machine: never a Windows device name (`con`, `prn`, `aux`, `nul`, `com0`-`com9`,
`lpt0`-`lpt9`, any case, with or without an extension) and never ending in `.`; the hub refuses such a publish (`name`, `files`) and
a node refuses such an item it is given.

- ADR-0182 adds kind 3, `system_prompt`, with exactly one `SystemPromptDef`. The content hash uses the existing
  framing with fields `system_prompt`, name, single-line description (1–512 UTF-8 bytes) and exact text (1–8192 bytes).
  Neither field may be blank. The same hidden-character checks apply. The device signs the digest, scope and revision
  timestamp as for every shared item. A matching scope alone never applies a prompt or consumes a skill or server slot.
  An older implementation cannot validate the kind and refuses it.
- **Messages** (`schema/agora/v1/share.proto`): `ShareItem { name, kind, mcp | skill | system_prompt }` (an MCP server is a program `command`/`args`/`env`
  or a remote `url`/`headers`; secrets as `{secret:NAME}`; a skill is a description and its text files), `ShareScope { project_id,
  kinds }`, and the owner's signed word `ShareItemSigned { item?, scope, issued_ms, item_hash, signer_device_id, signature, name }` (no
  item: a removal of `name`; for a publish `name` is `item.name`). Commands `ShareItemPublish` (127), `ShareItemList` (128), `ShareItemRemove` (129) are the hub's (publish and remove owner
  only); `ShareItemGet` (130) comes only from a node's connection. Results `ShareItemListResult` (CommandOk 43) and `ShareItemGetResult`
  (44). Events `ShareItemChanged` (92, hub-written, no content) and `ShareItemRefused` (93, a node about itself, a code and a reason).
  `AgentStarted.shared_items` (36) and `AgentSnapshot.shared_items` (53) name the items an agent was started with.
- **Items not given** (ADR-0122 Amendment B decision 7, t-2316): `SharedItemRef.not_given_code` (3) is empty for an item the agent
  was given. Set, the item is in the agent's scope but was not given, and the code says why, as a `share.refused` reason
  (`skills_not_loaded`, `skill_policy_file`, `kind_takes_no_skills`, ...); `item_hash` is then the version that was not given. A node
  sends such a ref only on a link that negotiated `share.items.not_given`, since an older hub or window would show it as given: its
  uplink sends any other hub the start without them (`agora_protocol::gated_events::for_link`), numbered as it was. A node lists what
  its agent was given first, then the skills of its scope that its launch refused (`skill_header`, `skill_policy_file`,
  `skills_not_loaded`, `skill_not_written`); a run taken up after a node restart says only what it was given. The hub keeps a code of
  at most 64 lowercase letters, digits, `_` and `.` in the agent's snapshot and leaves out an item with any other code, never showing it
  as given. Golden fixtures: `schema/fixtures/shared-item-not-given/`.
- **Content hash:** SHA-256 (lowercase hex) of `agora-share-item-content-v1`, NUL, then F(kind) F(name) and, for `mcp_server`,
  F(command) F(list(args)) F(pairs(env sorted by name)) F(url) F(pairs(headers sorted by name)); for `skill`, F(description)
  F(pairs(files sorted by path: path and the SHA-256 hex of its content))). F, list and pairs as in ADR-0059/0066.
- **Signed bytes:** `agora-share-item-v1`, NUL, then F(action) F(name) F(item_hash) F(project_id) F(list(kinds)) F(issued_ms),
  action `publish` or `remove` (an empty hash). Vectors: `schema/fixtures/signing/share-item-v1.json`, checked by
  `crates/agora-protocol/tests/share_item_signing.rs`. A node keeps the newest `issued_ms` per name and refuses an older word.
- **Codes:** `share.refused` (`reason`), `share.secret_missing` (`secret`), `share.unknown` (`name`).

## Durable cross-node task handoffs (ADR-0109)

`mesh.task_handoff.v1` is a generation 1 capability on the hub–node link. A node that opened its durable inbox offers it. A hub
offers it with its durable queue. An older receiver connects normally and uses the best-effort handoff path. Without negotiation the node answers `DeliverTaskHandoff` before grants with
`protocol.capability_missing` (`capability = mesh.task_handoff.v1`). Its local socket always answers with that error. After
negotiation the delivery passes the node's grant check like any routed command (ADR-0041): when `signed_commands` lists
`mesh.task_handoff.v1` (or `mesh.*`), it needs a live grant for that command, and it names no agent, so only a `node`-scope grant
covers it. The node also applies any grant requirement for the corresponding legacy `mesh.post` so negotiating the new command cannot
bypass an existing policy. An identical retry of a delivery the node already stored (the same delivery id and the same fields) gets the stored
receipt before that check, also once the grant has ended (ADR-0109 decisions 3 and 4); it changes nothing on the node. Any other
delivery without a live grant gets `approval.grant_required` before the node stores anything. An existing receipt file the node
could not load yields `mesh.unavailable` before the grant check because its acceptance is unknown.

- **Run identity.** `AgentStarted.run_id` (9) is an opaque 16-byte value. An empty field means the node has supplied no identity.
  A node keeps the value when it restates the same live process or takes it up from the holder. A new run or resume gets a new
  value, including when the local agent id is reused. Older peers ignore this field.
- **Delivery.** `DeliverTaskHandoff` (`CommandRequest` arm 110) is a hub-to-node command on the command stream. It names the
  `delivery_id` (1), `receiver_run_id` (2), node-local `agent_id` (3), `project_id` (4), `task_id` (5), `summary` (6), `refs` (7),
  `valid_until_ms` (8), `sender_node` (9) and `sender_agent_id` (10). Both opaque identities are 16 bytes. Retries keep the delivery
  id, run id, payload and deadline. The node checks the addressed run and project before accepting a new entry. Summary and refs
  remain untrusted data. A window cannot issue this command. The node refuses a new entry with `protocol.invalid_message`, naming
  the `field`, when `valid_until_ms` is more than 25 hours after the node's clock (the hub's 24 hours and one hour for the clocks
  to differ), or when `task_id`, `sender_node` or `sender_agent_id` is empty or longer than 256 bytes (or a sender id holds `/`).
- **Receipt.** `TaskHandoffReceipt` (`CommandOk` arm 32) echoes the `delivery_id` (1) and `receiver_run_id` (2). It acknowledges
  one durable inbox entry. The node stores each accepted delivery and its inbox number in one private atomic file under
  `<data>/handoffs/`. An identical retry gets the stored receipt, even after reading the entry or replacing the receiver run. The
  replacement run cannot see that entry. Reopening the store restores the original number for a held receiver run, before its
  endpoint accepts MCP calls. A file there that is not a record the node could have written (its format, its name, or an inbox
  number at or past the node's id clamp, 2^63 - 1), or that does not fit the limits below, is renamed with a `.rejected` suffix
  and the rest load; the earliest accepted records are kept when more are on disk than the limits allow. `.rejected` files are
  kept for a person to look at and do not count toward the limits. A file the node cannot read at that moment (an I/O error) is
  left in place and not loaded; its size still counts toward the byte limit until the next start.
- **Refusals.** A refusal stores nothing and returns no receipt.
  - `mesh.unavailable` is temporary: the store could not be written, the node has not reserved message ids yet, or the node is
    writing another delivery from the same link (it writes one at a time). The hub may retry before the deadline. The node gives
    the same code for a delivery whose `valid_until_ms` is not after its clock; the hub has stopped retrying it by then, and the
    outcome stays unresolved.
  - `mesh.rate_limited` is temporary: the sending agent passed the mesh's message rate.
  - `node.resource_limit` (`resource = handoff_records`, `limit = 1024`, or `resource = handoff_bytes`, `limit = 33554432`) means
    the durable inbox is full. It is definitive (ADR-0109 decision 6). The node answers it before it takes an inbox number or
    counts the delivery against the sender's mesh rate.
  - Every other refusal is definitive, and the hub does not retry that delivery: `approval.grant_required`, `node.policy_denied`
    (`rule = mesh.remote`), `mesh.recipient_unknown` (the run is not that agent's current run in the project),
    `mesh.body_too_large`, `mesh.too_many_refs`, `protocol.invalid_message` (including `field = delivery_id` for a different
    delivery under a stored id) and `protocol.capability_missing`.
- **Bounds for the queue and inbox slices.** A 16 KiB UTF-8 summary and at most 20 refs totalling 16 KiB use the existing mesh
  limits. The encoded command fits the negotiated frame limit (1 MiB by default). Per hub, keep at most 1,024 pending or unresolved
  deliveries and 32 MiB of encoded delivery data. Per node, keep at most 1,024 durable handoff records and 32 MiB of encoded inbox
  entries and receipts. Read entries may later release their payload bytes while retaining their receipt. In this slice a live
  run keeps its entries so the existing non-destructive inbox reads still work. The hub sets `valid_until_ms` to 24 hours after
  creating the delivery, in Unix milliseconds, and stops retries at that deadline. The node retains receipts through the deadline
  and accepts a new entry only before it. When a new delivery arrives, expired entries of ended runs are reclaimed; an entry counts
  as expired at its deadline, and never later than 25 hours after the node accepted it. Without a receipt, expiry leaves the
  outcome unresolved.
- **Hub recovery.** For a named task sent to a different node that negotiated the capability, the hub commits the board, its
  events and the encoded delivery together in SQLite. An acceptance from the board means the hub queued the delivery. The hub
  retries the exact persisted request on a capable connection until a matching receipt, a definitive refusal, or expiry. It
  compensates a definitive refusal only for the same shared-board task revision and when no earlier attempt may have arrived.
  A person who takes the task from its receiver (Take back, Mark done, Send to review, a give or a transfer to another agent)
  ends every kept delivery of it in the same transaction: one never sent becomes failed with `task.not_owner`, one that may have
  arrived becomes unresolved and is not sent again (a receipt still on its way makes it delivered).
  A lost reply or expiry never rolls back the task. Expired deliveries stay in the queue for reconciliation on the project board
  (ADR-0121). A receiver node process restart still applies the board's normal claim cleanup, including for runs taken up from a
  holder. The inbox receipt is independent of that cleanup.
- **Golden fixtures.** `schema/fixtures/task-handoff/` covers the run identity, request and response. The published `AgentStarted`
  fixture keeps its original bytes.

## Task handoff delivery status (ADR-0121)

`TaskHandoffDeliveryChanged` is a hub-owned `Event` arm (91). It names the delivery, project, task and hub-wide recipient key.
The delivery ID is 32 lowercase hex digits. States are pending (1), delivered (2), failed (3) and unresolved (4).
A definitive failure can carry the receiver's stable error code. An unresolved delivery whose reservation has been cleared
has `acknowledged = true`, with no change to task ownership. The hub records queue and delivery transitions with any related
board mutations in the same transaction. An older hub's pending queue is restated when the upgraded hub opens it.

`Snapshot.task_handoff_deliveries` (13) is ordered oldest first by the hub's event sequence. The hub keeps all active
deliveries plus the newest 256 settled outcomes (delivered, failed, and acknowledged unresolved). At the frame limit the hub
prefers active rows and then the newest settled rows. Active rows that do not fit follow as positioned delivery events at the
snapshot's position, before live events. The initial ping reply acknowledges the full snapshot, including these rows. Only the owner receives the delivery events and snapshot rows, matching the existing
shared board's team access. Once the hub persists expiry it never retries the delivery, even if its clock moves back.

`AcknowledgeTaskHandoff` (`CommandRequest` arm 126) is answered by the hub with `Empty`. It requires a signed-in owner and an
empty target node. A delivery must be unresolved. The hub removes its reservation and records acknowledgment in one
transaction. A repeated request for an acknowledged outcome succeeds while that outcome remains in history. A missing,
invalid or ineligible delivery ID is `protocol.invalid_message` with `field = delivery_id`.


### Node-local Review (ADR-0125 Amendment A)

A node with a durable local board offers `board.local_review.v1`. `LocalTaskReviewRead` (172) and
`LocalTaskReviewDecide` (173) name the writer in `target_node`, and the project, task and report revision in
the command. A reader needs access to the project on that writer. The read returns `TaskReviewReport` on
demand. A decision needs an unscoped owner session and a device signature which the node verifies.

`agora-local-task-review-v1`, one NUL byte, then F(writer), F(project), F(task), F(report revision),
F(decision), F(device), F(nonce), F(expires_at_ms). F frames the UTF-8 bytes with their decimal byte
length and a colon. Revision and expiry are unsigned canonical decimal integers and decision is
`accept` or `return`. The node verifies the signature, current owner trust and nonce, applies its routed
command policy, and checks the same project and report revision against the stored board before
committing. An older or conflicting revision is refused. Report contents stay outside snapshots.

A Return with words (Amendment E, `return_note`) is signed under a domain of its own, `agora-local-task-review-v2`, one NUL byte, the
eight fields above, then F(return note). One without words is signed as before; neither signature stands for the other. Vectors:
`schema/fixtures/signing/local-task-review-v1.json` and `local-task-review-v2.json`.

`LocalTaskBoardChanged` (117) carries public task metadata and a writer revision. The writer is the event's
certificate-authenticated producer. The hub checks project membership and bounds the task IDs, title and
anchor before storing or relaying it. Local cards use the project, writer and task ID together. The hub
scopes each card to that project on that machine. Windows set `Subscribe.local_review_boards` (3) to
receive the writer and revision in `Snapshot.local_review_boards` and writer-scoped local board events.
Cards that exceed the snapshot budget follow at the snapshot position. An older window receives
three-column task rows with writer-qualified presentation IDs. When a displayed card is removed, the
hub refreshes the older window from a snapshot on its current connection. It groups removals for one
second before refreshing. A legacy window reconnecting to a hub with local boards also starts from a
snapshot. After a writer starts its scoped board, its legacy events for that project stop changing any
rows. A scoped update or removal replaces that writer's matching old row through a snapshot. The
hub keeps the window's cursor before the replacement for up to one second while it groups the new
updates. Promotion retires that writer's remaining old rows and scoped board. The hub permanently
ignores that writer's legacy `TaskChanged` for the promoted project. Other writers' rows stay visible.
A writer removes a card with `remove_task_id`: today only its board retention does (t-6162, the newest 500 done cards per project
are kept; `docs/specs/mesh-tools.md`), once per removed card, after the upserts of the same change.

The node publishes changes only after the local board file commits. Startup and event-log resync
restate the saved metadata and cards in revision order. If a board-file write has an uncertain
outcome, the node keeps its last committed projection and refuses writes until it recovers that
file. The wire `Frozen` state records the durable handover, not a local disk error. Review-enabled
boards refuse the legacy `BoardJoin` before the broker can call `take_unfinished`. The current local
tools have no task deletion or archive operation.

### Promoting a node-local Review board

The hub starts promotion when at least two nodes are online in the project, the hub owner has enabled
Review there, and the source node has negotiated `board.join.v2`. Only the authenticated hub/node
link carries `BoardJoinV2` (174) and `BoardJoinCommit` (175). A local control client, dashboard
session or node-originated command cannot issue either request. A node with `mesh.remote = false`
stays local. The node applies its routed-command policy to `board.join.v2` in the named project.

The hub records a random 16-byte transfer ID before asking. The node durably freezes the project
and binds the snapshot to that ID, the project, its node identity and the destination's pinned
TLS authority and followed epoch. Every retry returns the saved `BoardJoinV2Result` (77). One
transfer carries at most 500 task rows and 500 lease paths, within one frame. It includes the full
task graph, latest reports and decisions, anchors and grouped live leases. The hub validates the
source, project, links, bounds and live runs. The destination limit for promotion is 500 tasks, including
Done cards. A shared board already at that limit can receive another board once task archiving is available
under [ADR-0148](../adr/0148-people-shape-the-board-and-agents-can-give-a-task-back.md) and frees space.
A card the person marked done, sent to Review or reopened joins without an agent, as it stood (t-18378).
A claim without a verified live run opens on the shared board. A conflict with a live lease refuses the whole transfer.

The hub stores accepted tasks, remapped links, leases, events and the outcome together. The node
stays readable and write-frozen until `BoardJoinCommit` changes the durable state. An accepted
outcome records task and lease ID mappings and switches the writer to the hub. An explicit refusal
resumes local writes. A restart, dropped reply or timed-out request retries the same transfer. A
replacement authority without its outcome leaves the source frozen. Lease holders can release
their grants with their original IDs. The receipt carries the hub time used to exclude expired leases.
Both ends retain the accepted receipt and the latest refusal per source and project. A fresh attempt
after refusal waits at least 60 seconds and requires a newer source revision.

### Legacy task retirement (ADR-0039 Amendment C)

The hub records `LegacyTaskRetired` (`Event` 121) in the same transaction as a legacy `BoardJoin` import. It names the project, the
authenticated source node, the source task ID and the new shared task ID. The hub retires the source node's unfinished local row and
suppresses late events for that row through the end of the source run. A subsequent run can use the same local ID for a different task.
The import chooses shared IDs that leave existing local cards reachable under their IDs.
Windows that showed the retired card replace their board projection from a fresh snapshot at the retirement boundary. Other windows
receive the shared task update directly. The hub clears the source run's retirements on its next authenticated startup and uses a
snapshot for a reconnect whose replay would include a suppressed old event.

### Shared-board Review (ADR-0125)

A hub operator opts in per shared project with `agora hub task-review enable PROJECT_ID`. The hub confirms the opt-in
through `TaskReviewEnabled` when it sees both nodes of the shared board online. It puts the enabled project IDs and
report metadata into the snapshot and sends metadata that did not fit at the snapshot position. Only the hub can
publish `TaskReviewChanged` and `TaskReviewEnabled`. A pending report keeps the legacy `TaskChanged.done` flag false.
The report payload stays with the board and a window with board access fetches it through `TaskReviewRead`.

`TaskReviewDecide` names the project, task, report revision and accept or return decision. It is handled on the hub
without a target node. The hub requires the authenticated owner, records the reviewer from that session and commits
the board and events together. A repeated identical decision by the same reviewer succeeds without a second event.
A stale revision or conflicting decision returns `task.review_stale`. Hub database version 21 prevents an older hub
from loading the board as ordinary claims.

ADR-0125 Amendment C: the unscoped owner turns a shared board's Review on or off from a window with `TaskReviewSet`
(`CommandRequest` 224: `project_id`, `enabled`), handled on the hub without a target node and audited. On does what
`agora hub task-review enable` does (`TaskReviewEnabled` once the project is shared). Off records `TaskReviewDisabled` (`Event` 139,
hub only: `project_id`), and the project leaves the snapshot's Review projects; it is refused `task.review_pending` (`task_id` of
the first) while a task of the board waits in Review, and `flow.needs_review` (`flow`, `step`) while a flow in force there asks for
one. Turning on a board with Review, or off one without, answers ok and records
nothing. A `folder:` id is `protocol.invalid_message` `field` `project_id` (that board's Review is its node's `board.local_review`).
The hub offers `task.review.set.v1` to the unscoped owner's window only, and the window offers the switch by it. Off judges the
waiting reports and writes under the hub's lock, so a report that lands meanwhile is seen; the request `agora hub task-review enable`
keeps goes with it, so the hub's look never turns Review on again by itself.


### A member's view of the shared board (ADR-0049 Amendment B addendum, t-945)

A member or viewer window sets `Subscribe.scoped_shared_boards` (4) to receive the shared board of every project it holds on at least
one machine; a scoped window without it gets no shared board, as before, and the owner's window ignores the flag. The hub projects the
board at that window's boundary only: a task whose owner runs on a machine where the person does not hold the project comes with an
empty `claimed_by_agent_id` and `owner_redacted` set (`TaskSnapshot.owner_redacted` 13 in the snapshot, `TaskChanged.owner_redacted` 6
live and in the overflow after the snapshot), so the window keeps the task held rather than open; the task's anchor, release giver and
reason, an agent creator and a report's reporter are each left out when their own agent is out of sight. Stored events, replication and
the owner's stream never carry the flag, a node cannot set it, and it grants no command. An absent flag means false.

### Shared-board subtask links (ADR-0126)

A node and hub negotiate `board.subtasks.v1` to carry `BoardCall { tool: "task_create_subtask" }` on the
authenticated node link. The project must be shared and have Review enabled. The hub stores the new task
and its parent link together with `TaskChanged` and `TaskParentLinked` (Event arm 96). Only the hub can produce
`TaskParentLinked`. Its fields are `project_id`, `task_id` and `parent_task_id`. Shared-board visibility applies
to this event and the snapshot field. `TaskSnapshot.parent_task_id` (7) is optional, and links that do not fit
follow with the other task metadata at the snapshot position. The initial ping reply follows this metadata
and lets the window resume at the snapshot position. Hub database version 22 prevents an older hub from
rewriting a board whose persisted parent links it cannot restore.


### Parent agent task acceptance notices (ADR-0128)

On a Review-enabled shared board, the hub operator enables parent notices with
`agora hub task-review notify-parent PROJECT_ID`. The hub matches a carried cross-machine helper's start result
and start event and verifies both runs are in the same project. When a helper submits a report, only a relation
already verified for that run can be bound to the report. The binding and report commit together.
Acceptance commits one pending notice with the board and its events. A full notice queue skips delivery and
records a diagnostic. Approval of the report follows its normal transaction.

The hub sends `DeliverTaskAcceptanceNotice` (request arm 133) only on a link that negotiated
`board.task_acceptance_notice.v1`. It carries the opaque delivery ID, recipient agent and run, project, task,
report revision, acceptance time and a deadline 24 hours later. The node verifies its mesh policy and signed
command restrictions and checks the addressed project and run. Its `TaskAcceptanceNoticeReceipt` (result arm 46)
identifies the delivery ID and run after the durable inbox write. Identical retries return the receipt and keep
the original inbox number. Older peers receive no fallback message. The hub database version is 23 to protect
the stored report binding during downgrade.

### An agent's unread Team chat items (ADR-0147 Amendment A)

`AgentUnreadChanged` (event arm 124: `agent_id`, `count`, `oldest_at_ms`) is a node fact about one of its own running agents: how many
mesh items wait unread for it (`agora_mesh::broker::Mesh::unread`: `message`, `ask`, `reply`, `handoff` and `task_accepted` items above
its read mark, never a `presence` or `delivery_failed` notice, never its own) and when the oldest arrived (0 with a count of 0). It is
content-free: no message id, sender, body, subject, reference or path. A node sends it only on a link that negotiated
`mesh.unread.v1` (both sides offered it; decided at every welcome, and kept while the link is down so a change meanwhile is buffered for
the same hub), on a change, at most once per agent every 5 s with the newest values, a drop to 0 at once. Every announcement (a
restart's or a resync's) says each running agent's count that is not 0 again right after the agents' `AgentStarted`, which cleared it
on the hub. A link that did not agree records nothing, and the next one that does is told every count that is not 0. The hub keeps the last one of a running agent in `AgentSnapshot.unread_messages` (57) and `unread_since_ms` (58);
the agent's `AgentStarted`, `AgentExited`, `AgentInterrupted` and its node's `NodeOnline` clear both, and an event for an agent that
does not run changes nothing. While the machine is offline the last value stays, as the agent's other last-known state.
`oldest_at_ms` is the node's clock, kept as sent: a window shows a time in the future as now. The event
reaches a window exactly where the agent's `AgentStateChanged` does (the viewer's grant for that agent): the count can include items
from senders that window cannot see, never who sent them or what they say. Both the hub and the node offer `mesh.unread.v1`, so an older
node never sends the event, and none is sent on a link that did not agree. Events buffered while the machine is offline go to the next
hub it reaches as they are; an older hub there decodes the unknown arm as an event with no body and ignores it.

### The keys of an agent's unread items (ADR-0147 Amendment B)

So that the window can count a channel post once, not once for each agent it reached, the copies of one post carry one id and the
unread count carries opaque keys (t-3966). Built so far: the schema, the hub and the node; both offer `mesh.unread_keys.v1`.
- `MeshPost.post_id` (11): 32 lowercase hex characters (16 random bytes) that the hub writes on a channel fan-out only (an agent's
  `#channel` post, or a person's Team chat post to everyone), the same in every copy of one post (an older node ignores it); a direct
  post has none, and with no randomness to give the hub sends none. The hub clears it on any `MeshPost` a node sends, as it
  overwrites `origin`. The receiving node keeps it with the inbox item (and in its inbox file) and drops a value that is not 32 hex characters. The agent never sees it, it is never a
  `reply_to`, and it grants nothing.
- `AgentUnreadChanged.keys` (4, `repeated fixed64`): one key for each of the newest unread items, at most 64; `count` stays the full
  count. A key is the first 8 bytes, big-endian, of SHA-256 over `agora-unread\0post\0` and the item's `post_id` when it has one, else
  over `agora-unread\0item\0`, the node's salt (16 random bytes in its state folder, never sent) and the item's inbox number. So the
  copies of one post have one key on every machine, local copies that share an inbox number have one key, and no key can be told from
  a sender, a machine or a number. A node sends keys only on a link that agreed `mesh.unread_keys.v1`; without it the event is as
  Amendment A has it.
- `AgentSnapshot.unread_keys` (64): the last keys, kept, cleared and admitted to windows exactly as `unread_messages`.

**The hub.** It stores an `AgentUnreadChanged` with no keys from a link that did not agree `mesh.unread_keys.v1`, and from one that
did with at most the first 64 and never more than `count` (`agora_protocol::unread_keys_kept`; none with a count of 0). It bounds
them again when it applies a stored row, so a row from before cannot widen them. A resend that differs from the held row only in its
keys is the same event (F2418). Its snapshot keeps them beside `unread_messages`, cleared by the same events.

**The node.** It keeps a valid `post_id` of an agent's or a person's post with the inbox item and in the run's inbox file (an
optional `post_id` key, dropped on reading when it is not 32 lowercase hex characters). Its salt is `unread-salt` in its data folder
(owner-only, made at the first start; a node that cannot read or make it keys only the posts that carry a `post_id`). On a link that
agreed `mesh.unread_keys.v1` each unread count carries the keys of the agent's newest 64 unread items, newest first, cut to the count;
a change of the keys alone is told like a change of the count (at most once per agent every 5 s). On any other link
`gated_events::for_link` sends the count without keys.

The window's Team chat badge counts each distinct key once across the running agents it shows, plus, for each agent, its
`unread_messages` beyond its number of keys. An agent of an older node, which sends no keys, adds its whole count as before. The
per-agent counts do not change.

**Wake reasons (ADR-0180).** On a node link that negotiated both `mesh.unread.v1` and `mesh.unread_wake.v1`,
`AgentUnreadChanged.wake_reason` (5) may explain why direct mail waits. This is independent of the opaque keys.
The node uses the same leader, first-turn and quiet checks as the notice worker. It drops a stale observation,
one for a different run or direct batch, and one superseded by a hook or inbox wait. The reason is an estimate,
never a receipt. It carries no sender, body, path or message identifier. A change to the reason alone follows the
same five-second limit as a count change. An empty inbox still clears immediately.

The hub clears an unnegotiated or unknown reason before storing the row and clears the reason at count zero.
`AgentSnapshot.unread_wake_reason` (67) follows the same scope and lifecycle as the unread count.
The window shows a short explanation in the pane header and the full one in the unread tooltip.
An older producer or a missing observation leaves the usual count alone.

**Wake outcome (ADR-0190 Amendment B).** On a node link that negotiated `mesh.unread.v1` and `mesh.unread_wake_outcome.v1`,
`AgentUnreadChanged.wake_outcome` (6) names what the bound host's acknowledgement said for the latest wake:
`UNREAD_WAKE_OUTCOME_STARTED` (the host started a turn) or `UNREAD_WAKE_OUTCOME_ACCEPTED_WAITING` (it accepted the wake without
starting a turn). Words only, no message id, body or host text. A change to the outcome follows the same five-second limit as a
count change, and it is cleared when the count drops to 0 as `wake_reason` is; on any other link `gated_events::for_link` strips
the field. The hub keeps the last outcome in `AgentSnapshot.unread_wake_outcome` (69), cleared with the unread state; an older hub
or window ignores the field. For a sender on another machine, the outcome notice uses `MeshPost.node_notice` word `outcome` only
between nodes that agreed on `mesh.wake_notice.v1`; its body shape is in `docs/specs/mesh-tools.md`. Fixtures:
`schema/fixtures/mesh-unread-wake-outcome/` (`crates/agora-protocol/tests/mesh_unread_wake_outcome.rs`).

**What stands in the way (t-14604).** On a node link that negotiated `mesh.unread.v1` and `mesh.unread_box.v1`, `AgentUnreadChanged.box`
(8) says why the node could not write its notice to an idle terminal agent at the last look: `UNREAD_BOX_HOLDS_TEXT` (text stands in the
input box) or `UNREAD_BOX_TOO_NARROW` (not even the short notice fits). Never any of the text. It goes when the notice reaches the agent,
a later look finds something else, someone types there, the agent works, another run takes its place, the count drops to 0, or the look is
older than 5 minutes; a change follows the count's five-second limit. The hub keeps it in `AgentSnapshot.unread_box` (78), cleared as
`unread_wake_reason` is, and a value it does not know as unspecified. On any other link `gated_events::for_link` strips the field, and an
older hub or window shows the count alone. `agora doctor` on the machine names the same agents.

### How mail reaches an agent (ADR-0175 decision 6)

So that the window can say an agent cannot receive mail, and a sender on another machine can be told its message waits unread, the
node states each agent's reach and may send a notice about its own agent (t-6332, the maintainer's OK 72190654a). Built so far: the
schema, and the notices to a sender (B1 to B3): both sides offer `mesh.notice.v1`; and the hub's keeping of the reach (slice C): the hub offers
`mesh.reach.v1`; and the node's sending of it (the node step): the node offers `mesh.reach.v1`, looks at its running agents' reach
once a second (`agora_node::reach_feed`), and says it again after an announcement's `AgentStarted`s, as it does unread counts; and
`resume` for a stopped agent (t-6402): the node says it for each agent its broker keeps dormant (ADR-0167 Amendment B), once per time
it went dormant, and an empty reach when that ends without a start.
- **`AgentReachChanged`** (`Event` 137, capability `mesh.reach.v1`, gated: `gated_events::GATED`): `agent_id`, `reach` and `reason`,
  words never text. `reach` is the mesh's own word for the agent (`agents_list` `reach`): `waiting`, `wake`, `unread`, `none` or
  `resume` (a stopped agent mail may resume), more may come; `reason` says why for `none` (`no_mesh_tool` first, later words such as `no_hook` or `no_ready_rule`) and is empty
  otherwise. Each is at most 32 bytes of `[a-z_]`. Content-free: no message, sender or count. Sent on a change only, at most once per
  agent every 5 s with the newest value, and only on a link that agreed `mesh.reach.v1`; on any other link the event goes without its
  body. Scoped as the agent (whoever sees it). The hub keeps the last of a running agent of the producer in its view
  (`agora_hub::projection`); a word that is not one clears it. For a stopped agent of the producer that ended by itself
  (`AgentExited`, not stopped by its node's start) it keeps only `resume` with an empty `reason`; anything else, empty included, clears
  it, as do the agent's next `AgentStarted`, its forgetting and a `NodeOnline` of its node.
- **`AgentSnapshot.mesh_reach`** (65) and **`mesh_reach_reason`** (66): the last `AgentReachChanged` of the agent's running process,
  kept by the hub from its step and cleared when the agent stops, then `resume` for a stopped agent as above; empty from an older node
  or a link that did not agree. A word a window does not know shows nothing; `none` shows "Can't receive mail", `resume` "Wakes on
  mail", and Team lists each member's reach.
- **`MeshPost.node_notice`** (12, capability `mesh.notice.v1`): set only by the recipient's node on its notice about its own agent
  `from_agent` to a sender on another machine, never on an agent's post: `unread` (the sender's direct items wait unread for it after
  10 minutes) or `gone` (its run ended and was not resumed, ADR-0167 Amendment B). `body` then holds only words,
  `count=<n> route=<word> reason=<word>`, never text. The receiving broker keeps it as a notice (kind `delivery_waiting`): never
  counted unread, never a wake, a Stop block or a notice in turn. The hub carries it only between two nodes that agreed on
  `mesh.notice.v1` (B3), in a notice's exact words with no refs, post id or person; any other is refused
  (`protocol.capability_missing`, `protocol.invalid_message` field `node_notice`), never passed on without its word, where it would
  be an ordinary message. A target not connected now is `node.offline`.
  ADR-0190 Amendment B adds the separate word `outcome` under `mesh.wake_notice.v1`. Its `delivery_outcome` notice also never
  counts as unread and never triggers a wake. Amendment E: `notice=started` with `route=typed|prompt` (the run said it, no host) goes only
  between two nodes that agreed on `mesh.wake_turn.v1` as well; otherwise `protocol.capability_missing` names that word.

Fixtures: `schema/fixtures/mesh-reach/` (`tests/mesh_reach.rs`). A sender on the recipient's own machine is told by its broker as
`delivery_failed` is, with no schema.

The broker's part (t-6332 B1) and the node's (B2). The node looks once a minute (`MeshServer::tell_overdue`) and tells each sender
of its own: `route=hook reason=not_read` when the agent's hook gave it the mail line for those items (`HookReports::report_mail`
calls `Mesh::told` with each verdict's newest); else the notice rule's last try of the run, `typed` (a terminal agent) or `prompt` (a
structured one) with the skip's word of its audit line (`not_ready`, `busy`, `no_leader`, `budget`, ...) or `not_read` once it
reached it; else `route=none` with why nothing wakes it: `local_policy`, `no_mesh_tool`, `host_restarted`, `first_turn`, or
`not_tried` when the node cannot tell. A sender whose items cannot wake the run because only its leader's do is told `route=none
reason=different_leader` (or `no_leader`) before anything else: a hook's or a try's word speaks of the leader's items. An older machine
passes these words on as they are. A dormant agent's kept mail (ADR-0167
Amendment B), what it held when its run ended or what came since, is told of at its ten minutes too, with `route=resume reason=ended`
(t-6459); what its senders were told stays with it, so a resume tells nobody twice.

A sender on another machine (B3) is told through its machine, while messages may cross nodes (`mesh.remote`) and the hub agreed on
`mesh.notice.v1`, and only for an item that came with its id there: the node posts `MeshPost.node_notice` `unread` from the
recipient, `reply_to` that id and `reply_to_node` the sender's machine, so it answers the message as the sender knows it. One the hub
could not take now (`node.offline`, `node.timeout`) is told again at a later look (`Mesh::notice_unsent`); any other refusal ends
it. The receiving node takes one only on a link that agreed, never from `hub`, with no refs or post id, in the exact words
(`WaitNotice::parse`), and files it as `delivery_waiting` from `<origin>/<from_agent>` (`Mesh::deliver_remote_notice`), counted
against that machine's rate and inbox room like its posts (F2530). The same limits apply to `delivery_outcome` under its own
capability. A refused outcome is not retried.
- **States.** An item the inbox tool handed is `read` (the read mark, ADR-0147); one up to the newest the agent's hook gave the fixed
  mail line for is `delivered` (`Mesh::told`, a high mark: the line says "read your inbox", so it covers every older item, one
  `mesh.wake_terminal = leader` did not wake for too); any other unread one is `waiting`. Delivered is not read.
- **The notice.** `Mesh::overdue` finds each sender whose direct items (the unread kinds, never a channel post, a notice or the
  agent's own) wait unread for an agent, one of them for 10 minutes or more, not told of yet: once per sender, coalesced, and again
  only for an item after the last one told of that waits as long, however many senders wait (a sender keeps its mark while an item
  of its waits, t-6459). Items the node's durable copy put back when it took the run up again after a restart are never told of, so a
  restart repeats no notice; a run resumed for mail puts back no copy, and its mail is told of as any (t-6459). A sender of the same broker gets a `delivery_waiting` notice from the recipient
  (`Mesh::notice_overdue`), whose `reply_to` is the newest waiting item and whose body is words only,
  `notice=<unread|gone> count=<n> route=<word> reason=<word>` (`WaitNotice`, which refuses any word that is not 1 to 32 bytes of
  `[a-z_]`; the post's words parse back the same way). `route` is how the node tried (`hook` for a delivered item, with `reason`
  `not_read`), `reason` why it did not reach. The kind is never counted unread, so it never wakes, blocks a Stop or is told of in turn,
  and the node keeps it across a restart as any notice.

### How long an agent and a request have waited (Office state-time supplement)

`AgentSnapshot.state_since_ms` (62) is `Event.at_ms` (the producer's clock) of the event that put the agent in its current `state`:
its `AgentStarted`, an `AgentStateChanged` that changes the state, its `AgentExited`, its `AgentInterrupted` and its node's
`NodeOnline` (which end it). An `AgentStateChanged` that repeats the state or only flips `reported` keeps the time, and so does an end
of an agent already done. A node that says an agent's run again (`AgentStarted` with `same_process`, after the node restarts or
resyncs) does not re-date it: an idle agent keeps its time, and an agent in another state keeps its time if the next
`AgentStateChanged` reports that same state back. An interrupted agent is dated by its `interrupted_at_ms` in the window when it has
one. `ApprovalSnapshot.requested_at_ms` (10) is the `ApprovalRequested` event's `at_ms`, as the hub keeps it. A snapshot lists the
waiting requests by it, oldest first (equal times by id, unknown ones last), and the terminal client shows and answers them in that
order; across machines it is as good as their clocks.
Both are scoped exactly as the agent and the request are; 0 means unknown (a hub that does not fill them). A window seeds an agent's
time in its state and a request's time from them, never later than its own clock, and from then on follows the events by the same
rule: the Office's "Waiting 3 min", the desk tags' time and the dated rows of its change feed survive a reload. Neither needs a
capability: an older window reads neither field, an older hub sends 0. Fixtures: `schema/fixtures/state-time/`
(`crates/agora-protocol/tests/state_time.rs`); the published snapshot fixtures read 0.

### An agent's activity line (ADR-0161)

`AgentActivity` (`commands.proto`: `agent_id` 1, `node_id` 2, `tool_kind` 3, `path` 4, `tool` 5, `step` 6, `cut` 7, `since_ms` 8,
`plan_done` 9 and `plan_total` 10, the last two below)
says in one line what an agent is doing now, from its structured stream only, never from a screen
([supplement](../reviews/2026-12-06-adr-0161-activity-schema-supplement.md)). An ACP agent's line is its newest tool call that is
pending or in progress (its `ToolKind` and first path), else its plan step in progress; an adapter's call has no status, so its tool
name is the line until the agent says something or makes another call. Only the current turn is read: a call left running in an earlier
turn, one seeded from the transcript file or a resumed session's replay, and a plan not reported again this turn give no line. A terminal
agent whose kind says where its hooks' input names a tool call (`docs/specs/agent-manifest.md`, `[hooks] tool`) has the tool's name in
`tool`, once the call has run for 10 s (ADR-0161 Amendment B); any other terminal agent has none of its own. The line exists only while the agent works, and a frame with none of `tool_kind`, `path`, `tool` or `step` clears it.
`path`, `tool` and `step` are the agent's untrusted words, redacted for the node's secrets as a chat follower is shown the entry they come
from (the same redaction, at the same cuts), then cut to 256 bytes (the end kept), 64 bytes and 120 characters, on a character boundary,
with `cut` set; a window adds "…". `since_ms` is the node's clock: a call's start, or when the node first saw the plan step.

It is not an event. It travels in its own memory-only frame on the events stream, kind 7 `AGENT_ACTIVITY`
(`agora_protocol::frame::kinds`), without `seq`, never in a node's buffer or the hub's event store and never replicated. A node sends it
only on a link that negotiated `agent.activity.v1` (both sides offer it), at most once per agent every 2 s with the newest line (a line
equal to the last one sent is not sent), and on each welcome of such a link the current line of every running agent that has one; the
node looks at its lines every 500 ms (`agora_node::activity`). The node offers it since ADR-0161's node step and the hub agrees since its
hub step (`agora_hub::activity`). The hub does not trust the node's pacing or cut: on a link that agreed it takes `node_id` from the
link, cuts `path`, `tool` and `step` to the same limits again, reads an unknown `tool_kind` as none, drops a frame with no agent id (or
one over 128 bytes) or one it cannot decode without ending the link, and paces each link to one line per agent every 2 s, a line over
that rate replacing the one waiting so the newest (a clear included) goes at its turn. On a link that did not agree the frame is ignored
as an unknown one. `since_ms` stays the node's clock, clamped to the hub's now, so a window should treat it as approximate. The hub keeps
the last line only for a running agent of that node it knows, in memory beside the agent's state, under the agent's hub-wide id
(`<node>/<agent>`, as `AgentSnapshot.agent_id`) with `node_id` set; a line for an agent it does not know running yet (its `AgentStarted`
is still behind it on the link) is tried again at the agent's next turn, at most 15 times, unless a newer one came. The line is in
`AgentSnapshot.activity` (63), and the frame goes to exactly the windows that get that agent's `AgentStateChanged` (a viewer's grant
applies unchanged), at most once per window every 250 ms with what changed; a line for an agent a window has not been told of yet waits
for at most 8 such looks (a window further behind on its events gets it only when it next changes), and the lines that changed after
it are sent again with it. A clear reaches a window as the frame naming the agent with nothing else. A window sent a snapshot is sent what changed after the
view it was made from, clears included; a window that resumed from its position without one (or got a kept refresh) is sent every line
and every clear there is, so a line it held from before is never left standing. A new run's `AgentStarted` (the same run said again
keeps it), the agent's `AgentExited`, `AgentInterrupted`, its node's start (`NodeOnline`) when the node does not take the agent up, and
the end of the link that set the line clear it (a newer link of the same node keeps the lines it set); a hub restart or a takeover starts with none.
The hub lists `agent.activity.v1` in its `Welcome` so a window knows a missing line means nothing in progress. A hub or window that does
not know the kind ignores it (section 3's node session, `live.ts`), so no other capability is needed. Fixtures:
`schema/fixtures/agent-activity/` (`crates/agora-protocol/tests/agent_activity.rs`).

**The plan's counts (ADR-0161 Amendment A, t-12306).** `plan_done` 9 and `plan_total` 10 (`uint32`) count the steps of the plan the
agent reported this turn, the plan whose step in progress `step` names: the steps whose status is COMPLETED, and all its steps. Both
are 0 when the turn reported no plan, which means no count, never "0 of 0". They are numbers about the agent's own plan: untrusted,
shown only, never used to decide anything. They ride on the line whatever it says, and a frame whose only content is the counts
(`plan_total` above 0 with no tool kind, path, tool or step) is a line, not a clear. A frame is a clear only when `plan_total` is 0
and it has no tool kind, path, tool or step: `plan_done` without a total is not a plan, so it is read as 0. The node sends at most 64 (its plan's step limit);
the hub clamps `plan_total` to 999 and `plan_done` to `plan_total`, and a window does the same before drawing. They need no capability
of their own. An older node sends 0; an older hub or window decodes the line without them, and reads a counts-only frame as a clear,
which draws nothing, as before. Build steps: the fields are defined and the node fills them (built), then the hub keeps a
counts-only line and clamps, then Home's Working card draws "2 of 5". A node from before its step sends 0. Fixtures:
`agora.v1.AgentActivity.plan`, `.plan_only` and `agora.v1.Snapshot.plan` in the same folder.

### A person's Team chat message (t-3741)

A signed-in person writes in a project's Team chat from a window, to everyone in it or to one agent
([supplement](../reviews/2026-12-07-team-chat-composer-schema-supplement.md)). All additions; nothing published changed, and there is
no new error code or signing domain.

- **The command.** `CommandRequest.team_chat_post` (202, `TeamChatPost`: `project_id` 1, `to_agent_id` 2, `body` 3), window to hub
  only, never forwarded to a node as itself. An empty `to_agent_id` is every running agent of the project that the person may see and
  give a task to; else one agent by its hub-wide id, running in that project. `body` is UTF-8, 1 to 4096 bytes after trimming, no NUL.
  The sender is the session's person, never a field of the request. The answer is `CommandOk.team_chat_posted` (93, `TeamChatPosted`:
  `message_id` 1, `delivered_to` 2, the agents it was handed to; agents whose node is offline or did not agree the capability are not
  counted and get nothing). `delivered_to` is the count of reachable agents when the hub decided, not a receipt, as for an agent's
  channel post. The request's `idempotency_key` (at most 128 bytes) makes a retry exact: the hub keeps the person and the key beside the
  message's id in its own store for a day, never in the event, so a retry answers the first outcome and sends nothing again, also after
  a restart. The key decides: the same key with another text answers the first post.
- **Who may write.** The owner, any project. A member, a project they hold a grant for on at least one machine (ADR-0049 Amendment B),
  and each recipient must pass the `TaskDispatch` check (an agent they can see and give a task to): a direct message to any other agent
  is `mesh.recipient_unknown`, and a channel post goes only to the agents that pass. A viewer is refused with `auth.forbidden`
  (`action` = `TeamChatPost`) and audited. Other refusals reuse codes: `protocol.invalid_message` (`field` `project_id`, `body` when
  empty or holding NUL, `idempotency_key`, or `target_node` when the request names a machine), `mesh.body_too_large` (`limit` 4096),
  `mesh.recipient_unknown` (`to`: an agent that is not running in the project or that the person may not reach, one answer for both),
  `node.offline` (a direct message whose agent's node is offline), `protocol.capability_missing` (a direct message whose agent's node
  did not agree `team_chat.post.v1`: nothing is recorded, as no agent would see it), `rate.limited` (`limit` 20 posts a person a minute,
  over all their windows). A channel post with no reachable agent is still recorded, with `delivered_to` 0. Each post and each refusal
  writes one audit row, action `TeamChatPost`, with the person, the project and the recipient (an agent's hub-wide id or `everyone`),
  never the text; outcome `ok` or the refusal's code (`target_node` included). Only the first rate refusal of its minute writes a row,
  as for the other per-person write limits, and a retry answered from its key writes none (the first post's row stands), so a loop of
  posts over the rate, or of retries, cannot fill the trail. The hub looks its kept keys over at most once a minute, so a key may answer a little
  past its day.
- **The record.** `Event.person_message_posted` (128, `PersonMessagePosted`: `message_id` 1 `p-<n>` from the hub's own stored counter,
  apart from the board notices', never reused after a restore; `project_id` 2; `person_id` 3; `person_name` 4, the display name when it
  was written; `to_agent_id` 5, empty for everyone; `body` 6; `delivered_to` 7), hub only, scoped as the project's other events, so
  every window entitled to the project shows it, also one opened later. A node never writes it.
- **The delivery.** The hub hands the message to each recipient's node as a `MeshPost` with `origin` `hub`, `from_agent` empty and
  `from_person` (9) `person:<person_id>` with `from_person_name` (10), at most 64 bytes, no control characters, no '/', for showing only
  (the node also refuses zero-width, bidi and byte-order characters in it and in the id). The hub leaves out of the name every
  character the node refuses and cuts it on a character boundary; an id the node would refuse (over 128 bytes) is sent as
  `person:_<hash>`, a form no id the hub makes can take (none holds '_').
  A channel post's `body` carries Team chat's channel prefix, `[#team] …` (as an agent's channel copies carry theirs; never text from a
  node's project id); a direct one has none;
  `reply_to` is empty. A node takes a person post only on a hub link that agreed the capability, with `origin` `hub`, `from_agent`
  empty, `from_person` `person:` and an id with no '/', ':' or control character, and the name within its bounds; it refuses everything
  else. It puts the post in the agent's inbox as a `message` (unread, it wakes `inbox_wait`) whose provenance kind is `person`
  ([mesh-tools.md](mesh-tools.md)), and writes no `MessagePosted` for it. A node's own agent ids never contain ':', so no agent can
  pass for a person.
- **Capability `team_chat.post.v1`** (`handshake::TEAM_CHAT_POST_V1`), on both links: a node offers it and the hub hands person posts
  only to the nodes whose link agreed it (an older node never sees the fields); the hub lists it in its `Welcome` to windows, and a
  window shows the composer only then. A node offers it since the node step (`agora_node::uplink_client::mesh_post_answer`,
  `agora_mesh::broker::Mesh::deliver_person`), which refuses a post that names a person but fails any condition above with
  `protocol.invalid_message` (`field`) or, on a link that did not agree, `protocol.capability_missing`, and under `mesh.remote = false`
  with `node.policy_denied` as for another node's post; it counts a person's posts per recipient against the mesh's message rate. The hub
  agrees it with nodes since its build step (`agora_hub::hub::team_chat`): it records the post first (the event, its counter and the
  key in one transaction; a store failure sends nothing), then hands it to each reachable recipient, best effort. The hub keeps each
  project's recent posts in a ring of their own (`hub/<project>`, ADR-0103's limits) and sends them in `Snapshot.recent_messages`, cut
  for a scoped window by the same rule as live (a post to everyone where the person holds the project on some machine, a direct one
  where they see its agent), so a window opened later shows them too; a client that does not know the body skips it. Its `Welcome`
  offers the capability to owner and member windows, never a viewer's. The window believes `PersonMessagePosted` only from the producer
  `hub`, and shows the composer only while its `Welcome` lists the capability (`apps/web/src/net/teamChatPost.ts`).
- Fixtures: `schema/fixtures/team-chat/` (`crates/agora-protocol/tests/team_chat.rs`).

### A message to every agent (ADR-0192)

The hub's owner writes one message to every running agent the scope matches, across projects and machines
([ADR-0192](../adr/0192-a-message-to-every-agent.md)). All additions; nothing published changed, and there is no new error code or
signing domain. Built in steps: the schema step (t-10592) names everything below; the hub step (t-10593) answers the command and hands
the copies to the machines linked now; the waiting list (t-10594) keeps it for the machines that are offline; the node takes a marked
copy from its node step (t-10595).

- **The command.** `CommandRequest.broadcast_post` (232, `BroadcastPost`: `scope` 1, `body` 2, `wake` 3, `deadline_ms` 4), window to
  hub only, never forwarded to a node as itself, and naming no machine (one with `target_node` set is `protocol.invalid_message`, `field` `target_node`). The sender is the
  session's person, never a field; only the unscoped owner may send it (a member, a viewer or an owner's device limited to projects:
  `auth.forbidden`, `action` = `BroadcastPost`). `body` is UTF-8, 1 to 4096 bytes after trimming, no NUL. `deadline_ms` is milliseconds
  since the epoch on the hub's clock: 0 is one hour from now, and any other value is clamped into [now + 5 minutes, now + 24 hours],
  never refused. The request's `idempotency_key` makes a retry exact, as for `TeamChatPost`. The answer is `CommandOk.broadcast_posted`
  (111, `BroadcastPosted`: `broadcast_id` 1, 32 lowercase hex characters; `delivered_to` 2, the agents it was handed to now, not a
  receipt; `waiting_nodes` 3, the matching machines that are offline and get it if they come back before the deadline).
- **Limits (the hub step).** 6 a person an hour and at most 1 a minute, over all their windows and the CLI (`rate.limited`, `limit` 6,
  and `retry_after_s`: whole seconds, rounded up, until both limits allow one, t-10721); a refusal for any other reason and a retry
  answered from its key spend nothing. At most 1000 recipients: counted over every running agent the scope matches wherever it runs,
  linked or not, and refused before anything is kept or sent (`protocol.invalid_message`, `field` `scope`). An over-long scope list is
  the same refusal; an over-long body is `mesh.body_too_large` (`limit` 4096).
- **Machines that are offline (the waiting list).** A machine that runs a matching agent (as far as the hub knows) but is not linked
  when the broadcast is written waits for it: `waiting_nodes` counts those machines, and the hub keeps the broadcast with their ids in
  its store (settings `broadcast.wait.<broadcast_id>`, written in the transaction of the record), not in the event log. When one links
  again before `deadline_ms`, the hub strikes it off in the store and then hands the copies, with the post's `post_id` and mark, to the
  agents its view shows running there that the scope matches, the broadcasts in the order they were written, at most 15 in one pass and
  another pass a minute later while more wait and that link is the machine's latest (a node takes at most 30 posts a minute from one
  person to one agent, and refuses the rest); at or after the deadline it gets nothing, and the broadcast is dropped (lazily, when it
  is next looked at). Once per machine, across links and a hub restart; a machine that comes back agreeing neither word is struck off
  and gets nothing. The agents are the view when the link opens, before the events the machine buffered while away. A late delivery
  writes no audit row and never changes the record's `delivered_to`. At most 32 broadcasts wait at once: one more that would wait for a
  machine is refused with `rate.limited`, `limit` 32 (audited, spending none of the person's 6), never an older one dropped; one that
  waits for none is not held by it.
- **Audit.** One row per broadcast and per refusal (the rate's after the first of its span, and a retry, write none), action
  `BroadcastPost`, recipient `everyone`, never the text. The scope's sizes and `delivered_to` are in the record, not the row (the audit
  table has no column for them).
- **The scope.** `BroadcastScope` (`project_ids` 1 at most 64, `node_ids` 2 at most 32, `kinds` 3 at most 32): a running agent that
  matches all three lists; an empty list is "all", and an id or kind the hub does not know matches nothing (never a refusal). It is
  defined in `events.proto`, since the record carries it.
- **The record.** `Event.broadcast_posted` (141, `BroadcastRecord`: `broadcast_id` 1, `person_id` 2, `person_name` 3, `scope` 4,
  `body` 5, `wake` 6, `deadline_ms` 7 the deadline the hub applied, `delivered_to` 8), hub only, shown to the owner's windows: live, and in
  a later window's `Snapshot.recent_messages` (kept in its own ring, `hub/#all`). A member's or viewer's window and an owner's device
  limited to projects are never sent it. A node never writes it.
- **The copies.** One `MeshPost` per recipient agent, as a person's Team chat channel post (`origin` `hub`, `from_agent` empty,
  `from_person`, `from_person_name`, the same `post_id` in every copy), its body prefixed `[#all] `, with **`MeshPost.broadcast`** (13,
  `BroadcastMark`: `broadcast_id` 1, `wake` 2) on a link that agreed `mesh.broadcast.v1`. The hub sets the mark only on its own copies
  and clears it on every `MeshPost` a node sends, as it clears `post_id`. A node that agreed only `team_chat.post.v1` gets the same post
  without the mark, as a person's channel post.
- **Capability `mesh.broadcast.v1`** (`handshake::MESH_BROADCAST_V1`), on both links and in the hub's `Welcome` to the windows of the
  owner of the whole hub. The hub agrees it with a node from its hub step; a node offers it from its node step. The hub publishes it and
  `team_chat.post.v1` among a machine's words (`NodeSnapshot.capabilities`), so the window counts who a message reaches before it sends.
- **Terminal clients.** The CLI and TUI send to the hub with an empty target and a fresh idempotency key per submission.
  For an explicit duration they add it to the client's Unix time in milliseconds. Otherwise they send zero.
  The terminal preview counts running agents on online machines in its snapshot. The final counts come from `BroadcastPosted`.

### Project GitHub tracking (ADR-0141)

`GitHubStateReported` is a node fact scoped to a project of that node. Each list has at most
100 items. The hub derives the binding machine from the authenticated event producer, clears its
binding reports on `NodeOnline` and excludes the reports from both live streams and replay to
clients. A hub predating this event decodes an empty body and advances the producer's sequence.
It cannot decode report fields for a client. `ProjectGitHubGet` reads the latest report from the hub
under the caller's current machine/project grant. A cache from an offline bound machine is still a
valid read. Only an owner or member can request `refresh`. The hub sends `GitHubPollNow` to the
bound machine when the link negotiated `github.tracking.v1` and stamps the session’s person.
The hub and node each limit refreshes to one per person per ten seconds and one per binding per
thirty seconds (`rate.limited`). The hub audits the request and its outcome. The node checks the
project and numeric repository id against its local binding and honors provider backoff. The
refresh answer confirms that the node queued the check. A later read reports its result.

`ProjectGitHubInvestigate` is a hub command for the unscoped owner of a project with an active
shared board. The hub resolves the numeric
repository id, item kind and number against the bound project’s last open-item lists. The board
record and stable item association are committed together. A repeat reuses the active task. Its
agent prompt receives the repository reference and a GitHub item URL, so external titles or
bodies do not become instructions in the task prompt.

### A project's GitHub through the machine's own `gh` login (ADR-0172)

Schema and node steps (t-6009); the window's connect is still to come, so a binding is made with the machine's own CLI. A node with a
read-only binding of kind `gh` reads the project's pull requests, issues and checks with the machine's own GitHub CLI login and reports
them as `GitHubStateReported`, as an App binding does, with `GitHubStateReported.read_only` (10) set; the hub copies it to
`ProjectGitHubResult.read_only` (11), from which the window learns which way a binding reads: `true` for a `gh` binding,
which never writes, so the window offers no actions, no drafts' Review action and no receipts there, and the node answers any of
them `github.binding_read_only`. The binding's machine is `ProjectGitHubResult.node_id`, as before. A `gh` binding whose machine has
no `gh`, or whose `gh` is logged out or gives no token, reports `GitHubPollState` `UNAUTHORIZED` (6), and the tab says to run
`gh auth login` there.

Capability `github.gh_read.v1` (`handshake::GITHUB_GH_READ_V1`), offered by a node only while its policy `github.gh_read` is not
`off`. The hub relays the three commands below only from the unscoped owner's session (`dispatch.rs`) and only to the node
`CommandRequest.target_node` names when its link agreed the capability (`protocol.capability_missing` otherwise):

- `ProjectGitHubConnectPlan` (217: `project_id`), not signed, changes nothing. The node reads its own project folder's `origin`
  (a github.com remote only, https or ssh), asks its `gh` for a token and GitHub for that repository, and answers
  `ProjectGitHubConnectPlanResult` (CommandOk 104: GitHub's `repository` owner/name, its numeric `repository_id`, `private`). It
  refuses with `github.remote_not_github`, `github.gh_missing`, `github.gh_logged_out` or `node.policy_denied`. It runs `gh` and
  spends the person's GitHub quota, so a node plans one repository at most once per 10 s, from the hub or its own CLI alike, and
  refuses sooner with `rate_limited` (`limit` 6) before `gh` starts. A plan that fails at `gh` or at GitHub counts too. The owner's empty
  GitHub tab asks each of the project's machines that offers the capability and lists those that answered a plan.
- `ProjectGitHubConnect` (218: `project_id`, `repository`, `authorization`). Over the hub it carries a `DirectoryAuthorization`
  signed by a trusted device over `project-github-connect-v1` (`agora_protocol::github_connect`; vectors in
  `schema/fixtures/signing/project-github-connect-v1.json`): the domain, one NUL byte, then `F(node_id) F(project_id) F(repository)
  F(nonce) F(expires_at_ms)`, with the same nonce cache and expiry rule as a directory action. The node checks the signature against
  its own trusted devices, its policy, that its folder's `origin` names `repository` (`github.repository_mismatch`, with the folder's
  `repository`, otherwise) and that `gh` reads it; then it writes a `[[gh_bindings]]` entry with the numeric id and answers
  `ProjectGitHubConnected` (CommandOk 105: `repository`, `repository_id`, `private`). From then on the binding follows the id, never
  the remote. The machine's own `agora node github connect` (over the node's local socket) needs no signature.
- `ProjectGitHubDisconnect` (219: `project_id`), not signed (it only narrows), removes that machine's `gh` binding of the project and
  answers `empty`, also when there was none; an App binding is not touched.

The token `gh` gives is held in memory for one poll's requests only and never sent in any message, log, event or URL. Through it the
node sends GitHub only a GET of `/repositories/<id>` or `/repos/<owner>/<name>` and a POST to `/graphql` of its one fixed read-only
query; anything else is refused on the machine (ADR-0172 build notes).
Fixtures: `schema/fixtures/github-gh/` (`crates/agora-protocol/tests/github_connect.rs`).

### Project GitHub action drafts (ADR-0143)

`ProjectGitHubResult.can_draft` advertises the hub-owned draft queue to the unscoped owner.
`ProjectGitHubDrafts` lists it when `change` is absent, or applies `create` or `dismiss` and returns
the resulting queue. Send an empty command target and the expected binding machine and numeric
repository id from the project read. The hub validates the current binding, item number and kind,
and the operation's text requirements. It preserves the exact text of a saved draft, up to 8192 UTF-8
bytes, deduplicates identical inputs, and stores up to 24 drafts per project. A queue scoped to a
different binding is hidden. Drafts remain owner-only, and editing the queue requires no GitHub
connection. Queue changes share the investigation write budget and their audit omits the draft text.
Drafts carry no approval and no node or provider receives these commands.

`github.action-prepare.v1` negotiates the read-only preparation step. An unscoped owner sends
`ProjectGitHubActionPrepare` with the expected binding and draft id. The hub resolves its stored
contents, forwards `GitHubActionPrepare` only to that machine, and rechecks the draft and binding
before returning `GitHubPreparedAction`. The preparing node checks its current local binding and
uses the scoped read token to resolve the current repository and item. It records the exact input,
GitHub App id and binding revision with a PR head SHA or the issue state and update time. The
node keeps at most 32 unexpired records with random 128-bit ids in private storage, for five
minutes. Preparation carries no signature or authority to write to GitHub.

`github.actions.v1` negotiates `GitHubActionExecute` and `GitHubActionStatuses`. The hub looks up
the bound machine and strips the binding node field before forwarding either owner-only command.
The machine reconstructs the ADR-0143 ES256 bytes from its private prepared record, checks expiry,
device and project allowance, requires the current local `allow_actions` setting, and resolves a
fresh provider revision with the scoped installation credential. The machine does not retry the
provider mutation. It writes the nonce and an unknown outcome atomically before sending, then
stores the provider receipt if confirmed. Prior attempts for a draft return its recorded result.
An unresolved attempt prevents another mutation on the same item. Ordinary status reads do not
call GitHub. An owner may supply `check_action_id` for an action with an unknown outcome.
The node checks the exact stored item using its read token. For a close or reopen it records
`Observed` and releases the block if it finds the requested state; that evidence records the state
rather than attribution. For a comment or review it records `Observed`, with the matched entry's
GraphQL id as `provider_id`, only when exactly one entry on the item is attributed to the attempt
(ADR-0143 implementation notes); otherwise the outcome stays unknown. A node without this (before
t-3217) answers such a check with the list unchanged.
A reopen draft may name a closed issue that is outside the open-item feed. Preparation checks
the bound repository, exact issue number and current closed state before offering approval.

ADR-0146 (t-6185) adds `GitHubPreparedAction.receipt_suffix` (13): the receipt marker a machine appends to a comment's or a review's
saved text, `"\n\n<!-- agora:receipt:v1:<the action id in lowercase hex> -->"`, so `input.text` is the saved text followed by it, the
exact body the preview shows, the decision signs and GitHub receives (an approval with no text gets it too). It is empty for an issue
close or reopen, and until the hub and the machine both agree on `github.action-receipts.v1`; until then a machine sends none and the
hub accepts only the saved text unchanged. A node offers `github.action-receipts.v1` (`handshake::GITHUB_ACTION_RECEIPTS_V1`) and
prepares with the marker only while its link's Welcome agreed on it; the hub agrees, and accepts a prepared action only when its
text, the suffix taken off (`github_action::saved_draft`), is the saved draft, and a suffix only from a machine that agreed and only
the marker of the action's own id. Because the journal keeps the SHA-256 of the whole signed text, a check then attributes a lost
comment or review to the one entry carrying its own marker, so two attempts with the same words are told apart.


### GitHub delivery facts (ADR-0144)

`Event.github_delivery_observed` (115) carries a node's receipt for a verified delivery. It names
the project, numeric repository and installation, provider delivery ID, and 32-byte SHA-256 digest
of the verified body. The producer identifies the node. The receipt stays in the hub's internal log.
The bound project's authorized read returns the latest 32 facts in `ProjectGitHubResult.recent_deliveries` (10),
newest received first, from at most 256 binding histories kept across the hub. Duplicate IDs or body hashes
within the retained history leave it unchanged. The hub validates the reporting machine's current repository binding.
This field contains typed facts with receipt time and sender login. The provider delivery ID and
body digest stay in the internal receipt. The raw body and webhook secret stay on the node.

Item observations cover opened, edited, reopened and closed issues and PRs. PR facts also cover
merges, synchronization, ready-for-review and conversion to draft. A push fact records the exact
full ref and nonzero object ID after a provider-confirmed push. Local Git observations and ref
deletions supply no published object. A fact is historical evidence for that repository and ref.
The tracking poll continues to own the current PR and issue lists.

### Shared-board task-time anchors (ADR-0095)

A node and hub negotiate `board.task_anchors.v1`. For an assignment the node may attach `BoardCall.owner_context` (10),
outside the agent's JSON. The hub accepts this attestation only from that run's authenticated machine in the project.
The hub sets the workspace identity from its own projection as the lowercase SHA-256 of `task-workspace-v1`, NUL, and the
qualified workspace or worktree key as UTF-8. `TaskAnchorChanged` (118, hub only) and `TaskSnapshot.anchor` (10) carry
the last assignment, including through completion and return. A compensating handoff restores its predecessor. Anchor
events commit with the corresponding board transitions. Metadata that did not fit a snapshot follows at its position.

`TaskAnchorConversationRead` (176) uses the routing, agent scope, node grants, redaction and page budget of `ChatHistory`.
The hub allows the owner and members scoped to the agent's project. The command selects the
current or retained predecessor transcript by its node-generated 16-byte identity. It reuses `ChatHistoryResult` with
an empty `archive_version` and returns `chat.history_unavailable` if no retained file matches. The identity remains
stable across paging and Resume. The task record carries no transcript data, tool session ID or workspace path.

A board owner may read the recorded commit and its history with `WorkspaceQuery` operation `history_at`, using the full
commit ID in `path`. It uses the existing workspace access and read-only Git result. The request is routed only to a node
that negotiated the capability.

### Shared board edits (ADR-0148)

Agent-authored task fields travel in `LocalTaskBoardRow.fields` (8), `BoardJoinTask.fields` (6) and
`BoardJoinTaskV2.fields` (14). These fields are optional. Local publication and transfers redact known secrets in labels
and release reasons. The hub validates the permitted metadata and qualifies a transferred release actor with the sender's
authenticated node ID. Shared board events remain hub-authored. A hub predating these fields ignores them during transfer,
so the transferred priority and labels are dropped.

A hub with `board.edit.v1` advertises it in a window's `Welcome` and negotiates it with a node that can relay `task_release`.
`BoardEdit` (command 179, result 79) runs on the active hub for an unscoped owner and requires an empty `target_node`.
It creates, changes, places, archives or restores a card on an authoritative shared board. Changing the text or place requires
an Open card. Archiving requires an Open or Done card. A create returns its new task ID and records the authenticated person as
`created_by`. Updates reach windows as `TaskFieldsChanged` (event 119, hub producer only). Active cards carry the same fields in
`TaskSnapshot.fields` (12), also sent as snapshot overflow when needed. Archived cards are omitted from snapshots and task lists.
`TaskFields.waits_on_archived` (8) signals that a retained unfinished dependency still blocks the card.
`TaskFieldsChanged.purged` (4) marks an archived row removed by retention. The hub stores the board and its events in the same
transaction. The shared board budgets and give-back tool are described in [Mesh tools](mesh-tools.md#shared-board-adr-0039).

### To do, Blocked and Reopen (ADR-0163)

A hub with `board.stage.v1` offers it in every window's `Welcome`. A window offers To do and Reopen only
when its hub sent it; an older hub's window shows no To do and offers no Reopen.

A node that writes its own board (ADR-0095 Amendment A) offers `board.stage.v1` on its link too (t-6186): it takes the owner's
`BoardEdit` for that board, sent by the hub to the node the command names (else `protocol.capability_missing`), under the grant's
project. It takes `create`, `change`, `place` and `reopen`; it refuses `archive`, and `finish` unless it offers `board.finish.v1`
(below) (`protocol.invalid_message`, `field: edit`), and an edit whose card its own store could not read back. The hub publishes the
word to windows (`PUBLISHED_CAPABILITIES`), so the owner's window offers To do, Reopen, Add inside To do and Move up or down on that
machine's board, and sends those edits to it. That board has no Archive.

Such a node also offers `task.read.local.v1` (t-6381): it answers a `TaskRead` for a card on that board, sent by the hub to the node
named as `target_node`, under the grant's project. The answer is the card's detail as plain text (at most 16 KiB, the node's secrets
taken out), its dependencies, its flow steps and reopens, and while the card is claimed its claim revision (else 0). An unknown card is
`task.not_found`, a project the board does not hold `board.unavailable`. The hub forwards it for the unscoped owner or a reader whose
grant holds the project on that node, only to a node that writes that project's board (else `protocol.invalid_message`, `field:
target_node`) and offers the word (else `protocol.capability_missing`); a scoped window's answer carries claim revision 0 and no actor
or assignee in its history. The hub clears checkpoint and transfer text and any note tied to a person, agent or assignee. It keeps
step and reopen explanations when the only actor is the system marker `flow:<name>` with a valid flow name. The answer reaches
the window only while the person still holds that project on that node when the answer arrives (a grant revoked
while the read was in flight: `auth.forbidden`, t-6622). The hub publishes the word, and the window opens such a card's details, read-only, only then. A `TaskRead` naming no
node is the hub's shared board's, as before.

- **To do.** `TaskFields.stage` (9, `TaskStage`) is the column a person put an open task in: `TASK_STAGE_UNSPECIFIED` (0) is the
  Backlog, so every task stored before stays there; `TASK_STAGE_TODO` (1) is To do. A person sets it with `BoardTaskCreate.stage`
  (6) and `BoardTaskChange.stage` (7, `optional`: the Backlog is the unspecified value sent explicitly). The change, like every
  `BoardTaskChange`, needs an Open card, so a stage change that arrives after an agent claimed the task is refused. A stage the hub
  does not know is refused (`protocol.invalid_message`, `field: stage`). `rank` keeps ordering within each column. A change that
  only moves the stage is recorded as `TASK_HISTORY_KIND_STAGED` (16).
- **Blocked.** `TaskFields.waits` (10) says the task depends on a task that is not done, archived or not: exactly what `task_claim`
  refuses as `task.blocked`. The board's keeper computes it, as it does `waits_on_archived`, whenever it sends the fields, and
  sends a dependent's fields again when the task it waits on becomes done, is reopened, archived or put back. Blocked is the
  window's view of open tasks with `waits`; their stage is kept.
- **A dependency in Review (ADR-0195).** A keeper that offers `board.review_deps.v1` (the hub in every window's `Welcome`; a machine
  that writes a board of its own on its link, published to windows) counts a dependency whose report waits in Review as met for
  starting a task (`task_claim`, Give, `task_take_next`, a transfer), never for finishing it: the owner's Accept or Mark done of it is
  refused as `task.blocked` until each dependency is done. There `waits` (10) is "a dependency is neither done nor in Review", still
  exactly what `task_claim` refuses, and `TaskFields.waits_on_review` (11) says every unfinished dependency waits in Review (startable,
  not acceptable). Both are computed, never stored; a dependent's fields are sent again when a dependency is reported, accepted or
  returned. A window shows "Waits for review of t-N" and disables Accept only on a keeper's word. Fixtures:
  `schema/fixtures/board-review-deps/`. Built step by step under t-10995 (this is the schema step; no keeper offers the word yet).
- **Reopen.** `BoardEdit.reopen` (6, `BoardTaskReopen`: `task_id` 1, `stage` 2) puts a Done card that is not archived back to
  Open, with no holder, in `stage`. Its report, summary and history stay; the history gains `TASK_HISTORY_KIND_REOPENED` (17) with
  the person. An agent must claim it again. A task that depends on it and is still open waits again; one already claimed keeps its
  claim. Reopening a subtask leaves its parent as it is: one fewer of its children is accepted. A decided report (accepted or
  returned) stays with its task through a Reopen or a Mark done, and an agent may claim a task whose report a person sent once it is
  returned: the hub's board and a machine's own board both read such a task back after a restart (t-6485; before, a hub refused the
  whole saved board as damaged after an accepted task was reopened, and kept it untouched, so this version reads it again).

An agent never sets either field: its task tools carry no stage (`valid_agent_task_fields`). A machine's own board keeps the person
edits made on it (t-6186): its row (`LocalTaskBoardRow.fields`) may carry a stage, a `rank`, `created_by` (a person's id, never an
agent's `node/agent`; `flow` for a flow's review task) and the node's `waits`, and nothing archived (`valid_local_board_fields`, on
the node reading its store and on the hub taking the row). A card that leaves a machine's own board for the shared one (a promotion
or a join) leaves those four behind rather than being refused (`transferred_task_fields`); the shared board's keeper reads its own.
The hub takes a machine's `created_by` on that machine's word, so the window says it as the machine's claim ("Created by Ada, as
laptop says"; a `flow` creator as "Created by the flow, as laptop says", no person) and the shared board's creator as before (t-6462,
`docs/ux/screens/board-creator-on-machine-{dark,light}.png`).

### Mark done and Send to review (ADR-0163 Amendment A)

A person's own move of a task to Done or Review, without an agent's report. `BoardEdit.finish` (7, `BoardTaskFinish`: `task_id` 1,
`target` 2, `claim_revision` 3, `reason` 4) with `TaskFinishTarget` `DONE` (1) or `REVIEW` (2). Only an unscoped owner sends it,
from a window, to the hub's board or to a machine's own board that offers `board.finish.v1` (below); no agent tool reaches it. `claim_revision` is the claim the window read (0 for a task
no agent holds); a changed state or claim is refused with `task.finish_stale`. Mark done takes an open or claimed task; a task in
Review is decided by Accept (`TaskReviewDecide`), and Mark done is refused there with `task.finish_stale`. A parent with an
unfinished subtask is refused with `task.finish_has_open_subtasks`. Send to review takes an open or claimed task and records a
`TaskReview` whose `reported_by_user_id` (7) is the person and whose `reporting_agent_id` is empty, with `reason` as its note. A
claimed task's claim ends as on Take back. The history gains `TASK_HISTORY_KIND_MARKED_DONE` (18) or
`TASK_HISTORY_KIND_SENT_TO_REVIEW` (19) with the person and the reason (bounded untrusted text), and the Team audit records the
`board_edit`.

A task done or in review by a person's move names no agent: its `TaskChanged.claimed_by_agent_id` is empty, and a pending
`TaskReview` with `reported_by_user_id` set writes no `COMPLETED` history row of its own (the move's row says it). Send to review is
refused (`protocol.invalid_message` `finish.target`) on a board without Review, and from Review, Done stays Accept: a Mark done there
is `task.finish_stale`. The Team audit row's action is `BoardEdit[mark_done,task=<id>]` or `BoardEdit[send_to_review,task=<id>]`.
A hub offers `board.finish.v1` in every window's `Welcome`; a window offers Mark done and Send to review only then, and only to the
unscoped owner (`dispatch::route` refuses any other `BoardEdit`).
Downgrade: a hub older than this version (0.3.65 and before) can't read a board after a person's Mark done or Send to review. It
refuses the saved board as damaged (a done task with no agent, or a review with no agent) and answers `board.unavailable`; the saved
record is kept untouched, nothing writes over it, and the board is read again once the newer hub runs. Recovering the board there
(ADR-0039 Amendment E) sets that record aside, so do not recover it on the older hub.

A node that writes its own board (ADR-0095 Amendment A) offers `board.finish.v1` on its link too (`t-6360`): the hub routes
`BoardEdit.finish` only to nodes offering `board.finish.v1`, the node checks `claim_revision` and releases any active claim in the
same durable commit as `Edit::Finish` (withdrawing untyped prompts and notifying the holder), and writes `reported_by_user_id` as the
role marker `"owner"` (since `BoardEdit` carries no acting user id) with `reporting_agent_id` empty. The node store uses
`VERSION_6` only when person-finished ownerless `Done`/`Review` rows are present, and the hub's `valid_row` accepts ownerless
`LocalTaskBoardRow` reviews with empty `reporting_agent_id` and non-empty `reported_by_user_id`. The hub publishes the word, and the
owner's window offers Mark done, and Send to review where that board has Review, on such a machine's board (t-6432): from a card's
Move to or a drop, asked in its details at the claim revision read from the machine (`task.read.local.v1`, below), for an open task
and for a held one.

Signed (ADR-0163 Amendment B): `BoardTaskFinish.authorization` (5, `DirectoryAuthorization`) carries the person's device signature
over `agora_protocol::board_finish::signed_message`: the domain `agora-board-finish-v1`, one NUL, then each of the machine, the
project, the task, the target (`done` or `review`), `claim_revision`, `reason`, the device, the nonce and the expiry as its byte
length, `:`, the field (vectors in `schema/fixtures/signing/board-finish-v1.json`). A node that offers `board.finish.signed.v1`
takes a finish on its own board only with it; the hub's own board does not read it. A node that writes a board of its own offers it
(the node step): it checks the signature before the board is read (the owner's device, trusted and not limited to projects; the
expiry within 5 minutes; the nonce spent once) and refuses an unsigned or otherwise bad one with `approval.signature_invalid`, an
untrusted or limited device with `auth.forbidden`, and, without the grants to check it with, takes no finish
(`protocol.capability_missing`). An agent's own `task_complete` reaches the board through the mesh and is not a finish. The hub
agrees on the capability from its own step (t-6605). From then on it sends a node that agreed on it a finish only with
`authorization`, passed on unchanged (an unsigned one is refused with `approval.signature_invalid` `approval_id` `board.finish`, and
nothing is sent), never falls back to an unsigned one, sends a node that offers only `board.finish.v1` the request as it came, and
lists `board.finish.signed.v1` in every window's Welcome, so the window stops saying the hub must be updated. A hub older than the schema step re-encodes the window's request without field 5, so its
node refuses every finish: the node never takes an unsigned one because its hub is older (a hub that would not agree could then
finish cards alone), and the window, whose hub does not publish `board.finish.signed.v1`, says the hub must be updated.

### Shared task detail, history and claim control (ADR-0148)

`board.history.v1` advertises `TaskRead` (182, result 81) and `TaskTakeBack` (183, empty success). They name a shared
project and task without a target node. An unscoped owner can read a retained card. A member must have the project grant
before the hub looks up the card. The member gets no history identity or report text for an ungranted agent machine.
Task history is recorded by the hub as `TaskHistoryRecorded` (122) in the board's transaction, and moves with the
event log in an export. Reads carry up to 100 recent entries per card from up to 1,024 entries per project, with text
limited to 2 KiB per entry. History is recent card activity. The hub audit trail keeps authoritative command records
separately. A member also gets an empty agent identity and report text when the agent has no machine-qualified identity.
Task detail is untrusted text and is limited to 16 KiB.

Only an unscoped owner can take back a claim or use a nonzero `TaskDispatch.replace_claim_revision` (7). The hub checks
the observed claim revision before the board can change. For reassignment, the target node must negotiate
`board.history.v1` and the target agent must have a live matching run in the same project. The hub binds the requested
revision to its dispatch reference. The node builds the prompt with earlier notes in their own untrusted block.
A confirmed prompt failure sends back the exact shared claim revision. A node's own claim for a give it carries out with
no dispatch reference (a leader's give, ADR-0155) adds `claim_revision_wanted: true` to the `task_claim` arguments, and the
hub answers it with the claim revision as for a dispatched claim, so a give the node drops (another leader, its prompt never
delivered) is given back the same way (t-4725); an older hub ignores the word. A node whose claim for a flow's give got no answer knows
no revision (t-18337). Its `task_dispatch_release` then has `dispatch_digest` instead of `claim_revision`: the SHA-256 of the give's
reference in lowercase hex, never the reference. The call is the machine's own, so its arguments are the machine's and no agent's. The hub
keeps that digest with the claim, on the flow's card, and releases at the
claim's own revision, so the same checks hold. A person's give and a leader's give carry a reference too, and a node gives back their
unanswered claim the same way (t-18528): beside the claim's dispatch provenance, in the claim's own transaction, the hub keeps a record of
its own with the agent, the digest and the claim's revision. It is no provenance and gives no notice; a failed answer to the dispatch drops the
provenance as before and leaves this record, which goes once the dispatch is done, the claim is given back or the card changes hands; the
hub keeps it across a restart. A successful legacy claim by the current live agent run also keeps this independent identity record
when its full-length reference has been forgotten or its leader's grant no longer holds (t-18985); neither case creates provenance
or authenticates a giver. A newly committed claim clears an earlier claim's provenance and identity separately, even for the same
agent and run; cleaning old provenance cannot remove the identity just committed. A done dispatch clears the record only when its
reference is still known and consumed. For a forgotten or unconsumed reference it can remain until the card changes hands; a node
that heard its claim's answer and sent the prompt never asks to release that claim by digest. A leader's give without a reference
(`claim_revision_wanted`) has nothing to name it by, and its unanswered
claim stays as before. A digest it does not find is `task.not_found`, and the node asks again for a while. An
older hub answers `protocol.invalid_message` (`field` `claim_revision`) and changes nothing. The node retries failed notifications on reconnect
while the daemon stays up. A stale release leaves a later assignment alone. The hub binds new dispatch provenance to a digest
of its own reference. Older provenance remains as stored when a later dispatch reply arrives without a matching digest.

ADR-0155 Amendment A (t-6712). On `task_dispatch_release` only, the target node may set
`BoardCall.dispatch_failure_reason` (11) outside the tool arguments. The hub stores it in
`TaskHistoryEntry.reason` (7) for a successful guarded release. The shared enum `DispatchFailureReason`
uses 0 for unspecified, 1 for a leader change, 2 for a stopped flow, 3 for expiry and 4 for refusal.
The node keeps the cause through reconnect. The reason is advisory and changes no claim or permission checks.
An older node omits it. Missing and unknown reasons keep the generic line in both clients.

### Recovering one damaged shared board (ADR-0039 Amendment E)

A saved shared board the hub cannot read is refused when restored: the board answers `board.unavailable` and the hub keeps its
bytes untouched. `board.recover.v1`, offered only to a window of the owner of the whole hub, advertises `BoardRecover`
(`CommandRequest` 185, result `BoardRecoverResult`, `CommandOk` 83), answered by the hub itself and never sent to a node. A member,
a viewer or a scoped owner gets `auth.forbidden` before anything else is looked at, except STATUS for a project their grant covers when the hub offers `board.recover.notice.v1` (to every window, Amendment F): that answers `board.unavailable` while the board is refused and `board.recover_not_needed` otherwise, each with `project_id` only, never the record's size or hash, and the hub reuses the verdict for 10 s (a RESET ends it at once); a `target_node`, an unspecified or unknown
`action`, or a `project_id` that is empty, longer than 256 bytes or holds a control character is `protocol.invalid_message`. The id is
folded (ADR-0115) and only the folded project's saved board is recovered. The command is taken only while that board is refused;
for a board that reads, or a project with no saved board, it is `board.recover_not_needed` (`project_id`).

- `STATUS` (3): the kept record's `total_bytes` and `sha256` (lowercase hex), no `chunk`. Read only and not audited; the owner's
  window asks it when it opens the Board panel of any board the hub keeps (one no node writes), and offers the recovery only for an
  answer with a record.
- `EXPORT` (1): at most 512 KiB of the record from `offset` as `chunk`, with the whole record's length and hash, and `next_offset`
  (0 when the chunk ends it); an `offset` beyond the record is `protocol.invalid_message` (`field` `offset`). The bytes are read as
  kept and never parsed. The first chunk is audited `BoardRecoverExport[project=…,bytes=…]` with its outcome, and is not given when
  that row cannot be written.
- `RESET` (2): only when `expected_sha256` is the kept record's, else `board.recover_mismatch` (`project_id`) and nothing changes. In
  one store transaction the record is set aside (at most 3 kept per project; the oldest goes), `board.<project>` is removed so the
  project's next board use starts empty, and `BoardRecoverReset[project=…,sha256=<12 hex digits>]` is written; it answers
  `kept_copies` and `set_aside_at_ms`, once a standby holds the change (`after_standby`). A refused RESET is audited with its code.
  The names under which the hub keeps set-aside copies are never sent.

### Project teams (ADR-0155, slice 1)

A node offers `team.v1` while its mesh writes its node-local boards' teams, and the hub agrees on it and offers it to every window
(t-2125 slice 2b-3b); a machine or hub of an older release omits it, and a team command to it is refused with
`protocol.capability_missing` for `team.v1`. The hub itself writes the team of a project its shared board writes (t-2931, below).

`team.v1` identifies the team protocol. The board writer is authoritative for the project team. `local_board_node_id` is the
writer of a local board and is empty for a shared board. A team command comes from an authenticated owner session. Assigning a
role and binding a run do not issue a grant.

`TeamRoleSet` (`CommandRequest` 189) names the project, exact current team version and the node's durable agent identity. The
identity uses the node ID, the node-local agent ID and the 16-byte first run ID from the authenticated agent ledger. The `change`
arm is required. `role = TEAM_ROLE_UNSPECIFIED` and `clear = false` are invalid. An unset `expected_run_id` assigns a non-leader
role without a live binding. Choosing a leader and setting a live binding require the exact 16-byte current run ID. `clear = true`
removes the role and its binding.

`TeamUnbind` (`CommandRequest` 191) removes the named identity's matching binding while retaining its role. It requires the exact
current team version and the exact 16-byte bound run ID. Version zero is the comparison value before the first team update.
A different version gives `protocol.invalid_message` with `field = team_version` and leaves team state alone. The client reads a
fresh team snapshot and lets the owner decide again.

Routing (t-2125 slice 2b-1): the hub sends `TeamRoleSet` and `TeamUnbind` to the machine of the identity they name
(`agent.node_id`), which writes that project's node-local board: a node-local team's members are its writer's own agents. An empty
`target_node` is filled with that machine; another `target_node` is refused with `protocol.invalid_message` (`field = agent`), and so
is an identity whose machine is not the writer of a node-local board of that project the hub has seen (an agent that moved). A
machine that has not agreed `team.v1` gets nothing: `protocol.capability_missing` for `team.v1`. The node refuses a project the
hub's shared board writes (`field = project_id`): the hub answers those itself.
Which one writes (t-6375, RM-66): a machine that still writes the project's board as its own (its `LocalTaskBoardChanged` state not
`PROMOTED`) writes its team, even when the hub has a board of the project too (Review turned on with `agora hub task-review enable`,
or a project shared before). The snapshot shows that machine's team (`local_board_node_id` set) until the board is handed to the hub,
so the owner's `TeamRoleSet`, `TeamUnbind` and `TeamGrantSet` naming that machine (its `target_node`, else the identity's machine; a
grant's end names neither, so any such machine) go to it, never to the hub's copy. `agora team` reads the team of the agent's machine
when the snapshot holds one, else the hub's.
The node also refuses a project that is not its own (`field = project_id`). Its own projects are those it was started with
(`node_projects`), those its node-local board has, and those whose folder the owner confirmed on it (agents launched from a chosen
folder), compared folded (ADR-0115; t-6016). The same check applies to `TeamGrantSet`, `TaskTransfer`, `TaskTakeBack` and
`TaskCheckpointProbe`.

The hub's shared board's team (t-2931, ADR-0155 slice 3): the owner's `TeamRoleSet` and `TeamUnbind` for a project the hub's
board writes (one loaded, or stored under `board.<project>`) are answered by the hub and never forwarded. The hub proves from its
view what a machine proves from its ledger: the named agent is the one its machine (`agent.node_id`, the view's own key) announced
under that 16-byte first run (`AgentStarted.first_run_id`, from that machine's authenticated connection) and works in that project
(else `field = agent`, or `first_run_id` for another first run); a bound run is the agent's live run (else `expected_run_id`). The
change follows the same rules and refusals as on a node, `team.joining` while the board is being joined; it is stored with the board
and the hub's statement of it (`TeamChanged`, producer `hub`, `local_board_node_id` empty) in one transaction before
`CommandOk.team` (no writer) answers. The stored board keeps the team (`team`: version and members), which a hub of an older release
ignores (it keeps the board and loses the team). When the hub sees a bound run end (the agent's exit, interruption or next start, or
its machine starting again), it unbinds that role at the next version with its own statement, on live events only: a rebuild of the
view or a standby replaying the log states nothing new. The hub's copy fills `Snapshot.team` (no writer) and `team_role` for the
windows that see that shared board (a scoped window: with `Subscribe.scoped_shared_boards`, a project it holds).

A board handed to the hub (`BoardJoinV2`, t-2931 slice 3d-2) brings its team (`BoardJoinV2Result.team`, 7): every member an identity
of the source machine, well formed, at most one leader and 256 members, at a positive version; anything else refuses the join. The
hub installs it on the board at that version in the join's own commit and states it (`TeamChanged` with `full`, producer `hub`, no
writer); right after, a binding to a run the hub does not see live is unbound as its own next version. A task's `reviews` (15) maps
through the join's task ids as `parent_task_id` does (an unmapped one refuses the join), and every joined task counts its holders as
unknown, so no agent may review it or, for a review task, the task it reviews (S3 (a)). A board that already writes a team of that
project (one set on the hub, or another machine's joined one) takes no other: a join that brings a team with members is refused (the
machine keeps its board and team); one without a team, or with every role cleared, is taken and installs no team. Once the source
machine says its board is handed over (`LocalTaskBoardChanged` `Promoted`, final), its own team of that project leaves the hub's
copy, and its later `TeamChanged` for that project is not taken (at any version) nor shown to windows; another machine's own team of
the project is not touched.

The machine's side (t-2931 slice 3d-3): a project with a team (a positive version, also with every role cleared) or a review link is
prepared only for a hub whose `Welcome` agreed on `team.v1`; to another one the join waits. A project on the board for its team only
(Review off) is never prepared. Its state statements say so (`LocalTaskBoardChanged.team_only`, 6, t-6238; the hub's copy carries the
last one as `LocalReviewBoardSnapshot.team_only`, 5, and states it again in a snapshot's overflow), so a window shows that board as
the project's one board when the hub's copy holds nothing of its own (no card, not shared, the only such machine board), with Review
off; an older node's board without the flag is a Review board, as before. The prepare freezes the team with the board (team commands answer `team.joining`) and carries it at
its version, with each card's `reviews` by its id on that machine; a retried prepare gets the same snapshot. A refusal unfreezes
both, and the same team is not offered again for an hour after the refusal (the hub's time, or this machine's first look at it if
earlier) unless it changes (a refusal says no
reason, and the hub's board may already write a team). An accepted commit is applied only while the machine's team is still the frozen one, otherwise it is refused and the board
stays frozen; applied, the team leaves the machine in the same write as its cards, and no change of it still queued is sent.

`CommandOk.team` (86) returns the updated `ProjectTeam`. `Event.team_changed` (125) carries the same project and board scope,
the new version, and all member updates and removals from the transaction. Clients apply that delta together. It records the
acting person's and device's identifiers. Project members who can see that board receive its team changes and actor identity.
`Snapshot.team` (18) contains assigned roles for boards visible to the requesting window.

`TeamChanged.full` (8, the slice 2a-2 supplement) marks a node's full statement of a local board's team: `upserted` is the whole
team at `team_version` and `removed` is empty. A `TeamChanged` without it stays a delta. The rules:

1. A node sends `TeamChanged` only for a project its own local board writes, with `local_board_node_id` its node ID: a delta at
   each change, and one full statement per such project at each Welcome that lists `team.v1`.
2. A node's `TeamChanged` going to a hub that did not agree `team.v1` is sent without its body: its sequence number is consumed and
   nothing fails (`agora_protocol::gated_events`).
3. The hub takes a node's `TeamChanged` only when `local_board_node_id` is the producer (the link's certificate) and that node's
   board writes the project. Anything else is kept without its body (sequence consumed), never refused: a refusal would end the
   node's session and the unacknowledged event would come back at every reconnect. A standby replaying the hub's log does the same.
4. A full statement replaces the hub's copy of that team at its version, also at the version the hub holds (after a takeover the
   copy may come from another history). A lower version is ignored and logged once.
5. A delta applies only at the held version + 1; another is dropped, and the next Welcome's full statement repairs the copy.
6. The hub never forwards a node's `full` to a window. When a node's full statement changed the hub's copy, the hub states the team
   itself: a `TeamChanged` with `full` (producer `hub`, `local_board_node_id` the writer), sent only to windows whose `Subscribe` set
   `team_restatements` (5); such a window replaces that team at that version and clears a stale mark. A window without it keeps a team
   whose version it saw skip stale until its next `Snapshot.team`.
7. A full statement holds at most the team member cap (256 members), about 142 KiB at the worst, under the 1 MiB frame payload.

The hub keeps each node-local board's team from its writer's statements on a link that agreed `team.v1` (t-2125 slice 2b-2b):
the copy fills `Snapshot.team` for every window that may see that board (a scoped window: its projects' boards) and
`AgentSnapshot.team_role`, matched on the agent's first run in the owner's snapshot and otherwise on the live run bound to the role.
A window gets the writer's deltas as they come, and the hub's restatement after a node's full statement changed the hub's copy
(rule 6) when it set `Subscribe.team_restatements`; another window keeps a team it saw skip a version stale until its next snapshot. The hub keeps a statement only when it keeps the rules that need no held team
(an identity of the writer's machine, a 16-byte first run, a known role, a bound run of 0 or 16 bytes, at most 256 members, no
removals in a full statement, at most one leader among the members it names); one that breaks them is kept without its body and
reaches no window. A delta that would leave two leaders depends on the team held: the hub drops it, and a window drops it too and
marks that team stale. On a link that did not agree `team.v1` every node `TeamChanged` is kept without its body.
`AgentSnapshot.team_role` (60) is unspecified for an agent without a role or when the window lacks access to that agent's project team.

`AgentStarted.first_run_id` (40) is the node ledger's proven immutable 16-byte first run. It is empty when unproven, including
older ledger entries. The writer refuses a supplied identity that has a different length or does not match the authenticated
node event. The unscoped owner's window receives it in its snapshot (`AgentSnapshot.first_run_id`, 61) and in the `AgentStarted`
events it gets (t-2980), so it can choose an agent started, or give a role to a run resumed, after its snapshot. Every other window
gets it empty in both. This supplies the identity for an unassigned agent too.
The current active run remains separate.

`BoardJoinV2Result.team` (7) carries the durable team at the frozen transfer's exact version, including a positive version
with no roles. `BoardJoinTaskV2.reviews` (15) is a source-local task ID mapped with the other task links at commit. A missing
mapping refuses the transfer. The hub installs the whole board and team together. The node keeps its current writer when the
destination cannot preserve Team state or review links. The first Team write adopts a durable V2 board if needed and keeps
existing rows, ownership and the Review setting. The writer refuses agent review of an imported task when the reviewed task's
former-holder history cannot be proved complete. The schema-only implementation refuses a V2 transfer containing either new
board field until the writer supports it.

`TaskSnapshot.reviews` (14) is an optional ID of a task on the same board. The participating Mesh `task_create` call supplies the
link in `BoardCall.arguments_json` on a shared board. The local MCP broker uses the same argument. Send it only once that writer
advertises `team.v1`. The writer validates the link and uses the reviewed task's holder history for eligibility. The writer states
the link on every change of the card, including its creation (`TaskChanged.reviews` or `LocalTaskBoardRow.reviews`, ADR-0155 Amendment C).
The window uses a link only when it holds a different task on the same board with that id. A missing link leaves both reports independent.

t-3069 adds two tool values to `BoardCall`, no new message or field: `team_status` and `team_role` (empty arguments) for a shared
project, which the hub's board answers from the team it writes. A node sends them, and `task_create`'s `reviews`, only on a link
whose hub agreed `team.v1` and answered a `team_status`: a hub released with `team.v1` before them (0.3.56) refuses the tool as unknown
(`protocol.invalid_message`), and the node then sends neither on that link until its next Welcome. The caller's identity is the link certificate's node, `from_agent` and that node's `AgentStarted.first_run_id`
for the agent in the same project; the call carries none. A project that is not shared answers `BoardResult.shared` false, as any
board tool does. Neither tool changes the team.

### The leader's grant (ADR-0155 slice 2)

Schema step (t-2128), inert: nothing offers `team.leader_give.v1`, the hub answers `TeamGrantSet` with `protocol.capability_missing`
(`capability`: `team.leader_give.v1`) to its unscoped owner and `auth.forbidden` to members and viewers, with or without a machine named,
and a node refuses it the same way before any idempotency match. The build steps (t-2128 plan, `docs/reviews/2026-12-06-t2128-leader-grant-plan.md`)
make it the only thing that gives a leader anything.

- **`TeamGrantSet`** (`CommandRequest` 190), from the owner to the project's team writer: the project, the exact current team version, and
  either a signed `grant` (issued or renewed at the next version) or `end` = true (the grant in force ends at the next version). An end
  is not signed: it only narrows, and it is an authenticated owner command like a role change. Answered with the team (`CommandOk.team`).
- **`TeamGrant`**: `project_id` (the folded id, ADR-0115, as the writer keeps the team), `leader` (the leader's `TeamAgentIdentity`),
  `bound_run_id` (16 bytes: the leader's bound run; a new run needs a new grant), `team_version` (the version its own statement makes; it
  stays in force at later versions until a statement ends it: Remove, a renewal, the leader changed or unbound), `actions` (`give`,
  `create`, `take_back_stale`, and ADR-0156 decision 10's `move_on_quota`: at least one, sorted by their bytes, without repeats; the
  window and CLI default to `create` and `give`, never `move_on_quota`; a machine that does not know an action refuses the grant),
  `include_skip_permissions` (the leader may also give to an agent that acts without asking; off by default), `issued_at_ms` and
  `expires_at_ms` (at most 24 h apart; 4 h by default), `nonce` (32 lowercase hex, fresh), `signer_device_id`, `signature`.
- **Signed bytes** (`agora-team-grant-v1`, `agora_protocol::team_grant`): `agora-team-grant-v1`, one NUL byte, then `F(project_id)
  F(leader node_id) F(leader agent_id) F(first_run as 32 lowercase hex) F(bound_run as 32 lowercase hex) F(team_version) F(actions joined by
  ",") F("1"|"0" include_skip_permissions) F(issued_at_ms) F(expires_at_ms) F(nonce) F(signer_device_id)`, where `F(x)` is the decimal byte
  length of the UTF-8 text, `:`, then the text; numbers as canonical decimals. ES256 over those bytes. Vectors:
  `schema/fixtures/signing/team-grant-v1.json` (written by a separate implementation; the window signs the same).
- **Signer rule**: one of the owner's trusted devices, as for the widening actions a machine checks itself (`grants.rs`, as a quota
  group's signature): a device limited to projects does not sign a grant. Checked by the writer when the grant is set (the owner's own
  act, which alone may renew the device's trust), and again by every node that acts on a leader's give, against its own trusted devices
  and without renewing anything (t-2128 review, C1).
- **Where it is checked** (ADR-0155 point 4, built in t-2128's later steps): the writer applies a leader action only for the grant's
  bound run, with the action in the grant, before its expiry, and while the grant is in force at the current version; a receiving node also
  checks the 24 h cap and the times by its own clock, and keeps durably the highest team version, the newest grant version and the last end
  version it saw per project, so an ended grant cannot come back (t-2128 review, C2).
- **Error codes**: `team.not_leader`, `team.grant_expired`, `team.grant_refused` (`reason`: `policy`, `skip_permissions`, `version`,
  `signature`); `docs/specs/error-codes.md`.
- **Built on a node's board** (t-2128 S2b, S5a): a node whose board writes teams offers `team.leader_give.v1`, and the hub forwards the
  owner's `TeamGrantSet` to the one machine whose node-local board writes the project's team (a grant's leader must be that machine's
  agent, otherwise `protocol.invalid_message` `field` `grant`); a project without such a writer (shared: the hub writes its team) or a
  machine that did not agree takes none (`protocol.capability_missing` `team.leader_give.v1`). It takes a grant only for that project's folded id, made at the
  next version, naming the leader as its ledger shows it (this node, the recorded first run, an agent of the project) bound to the run
  the supervisor runs it under now, with an owner device's signature (`protocol.invalid_message` `field` `grant` or `team_version`,
  `approval.signature_invalid` `approval_id` `team_grant`, `auth.forbidden` for a device that is not the owner's, `team.grant_expired`).
  `end` = false is `field` `change`, and so is an end with no grant in force. The grant is kept with the team in
  `local-task-boards.json`, which is then written at version 3 (an older node sets it aside), and any change that moves or unbinds the
  leader ends it in that version.
- **Built on a shared board** (t-2128 S7a): the hub answers the owner's `TeamGrantSet` for a project its shared board writes itself, as it
  answers `TeamRoleSet` there, and forwards nothing. It takes a grant by the node's rules (the folded id, the exact next version, the
  shape in `agora_protocol::team_grant::shape`, which the node uses too), naming the leader as its machine announced it (its first run,
  an agent of the project) bound to its live run (`protocol.invalid_message` `field` `grant`, `team.grant_expired`), signed by a device
  the session's person registered on this hub and did not revoke (`approval.signature_invalid` `approval_id` `team_grant` otherwise,
  naming no device). The hub's check is its own: every machine checks the grant again against the owner devices it trusts before it acts
  on it (S8). The grant is kept with the stored board as the owner's signed bytes (`team.grant`, hex; an older hub ignores the key and
  the grant is lost on a downgrade) and read back from those bytes alone; a damaged one is left out, the team kept. The hub's statement
  carries it (`TeamChanged.grant`), the hub's copy keeps it, and the snapshot's `ProjectTeam.grant` holds it for the owner's full
  window only. Every 5 s the serving hub ends a grant whose expiry it reached, at the next version (`grant_ended`); a renewal states only
  its new grant, never `grant_ended`. A grant a machine handed over with its board (`BoardJoinV2Result.team`) is not taken: the owner
  grants again on the shared board. The leader gives on a shared board through the hub from S7c ("A leader's give on a shared
  board"). The hub offers `team.leader_give.v1` in its `Welcome` to the unscoped owner's window (t-2128's window step), which offers
  the leader's permission on the shared board by it (a machine's own board by that machine's published word); from t-3205 S11c it
  also offers `team.move_on_quota.v1` there, since the hub carries the leader's hand-on (S11b). A machine that does not trust the signing device keeps the grant out (S7b) while
  the window shows it in force (follow-up).
- **The machines keep the hub's statement** (t-2128 S7b): the hub sends `CommandRequest.team_statement`, a full `TeamChanged` of a
  shared project's team (no writer, the grant in force), to every node that agreed `team.leader_give.v1` or (ADR-0175 decision 5,
  t-6332) **`team.statement.v1`** and has an agent or a checkout of the project in the hub's view. Every node with a mesh offers
  `team.statement.v1`, team writer or not, and keeps the statement as below, so a machine that writes no board knows the project's
  leader too; the word is not `team.leader_give.v1`, which the hub also reads as "this machine writes teams". The statement goes: at its Welcome, after each stored change (a role, a grant, its end at expiry, a sweep), when the
  board is joined or loaded, and to a node that announces its first agent or checkout there. Nothing waits on its answer: the hub reads
  it off the router (at most 256 at once, 60 s each), and a refusal for its version is said once per pair of versions in the hub's
  log and as an audit row (`TeamStatement`, outcome `team.grant_refused`, the node and the project); a statement the node takes clears
  it. ADR-0174: the same moment is the hub's event **`TeamStatementRefused`** (`Event` 134, producer `hub` only: a node that sends one
  is refused, `protocol.invalid_message` `field` `team_statement_refused`) with `project_id`, `node_id`, `kept_version` (0 from a
  machine of an earlier build) and `hub_version`, the refused statement's; one with `cleared` (and the versions of the refusal it
  clears) when that machine next takes a statement of the project or is forgotten. A refusal for a new pair of versions replaces the
  last. The hub's record of what it said starts empty at its start, so the next Welcome says a refusal that still holds once again in
  its log and audit trail; the event is written only by the serving hub, against what its view holds, so that adds none, and a
  statement taken clears a refusal recorded before the start too.
  **`ProjectTeam.refused_by`** (6, `TeamRefusal`: `node_id`, `kept_version`, `hub_version`, `since_ms`, the first event's `at_ms`)
  holds the refusals not cleared, by node id, so a window opened later shows them. Both are the owner's full window's only, like the
  grant: a member's, a viewer's or a scoped window gets neither, and neither is in an agent's `team_status` or `team_role` answer.
  The window offers the fix, `agora team reset-kept PROJECT_ID` on that machine while its local service is stopped. A board the hub
  stored but has not loaded, and a team at version 0, are not stated. A node takes one only for a project of its own (one it was started
  with, or one whose folder the owner confirmed on it by a start there, before this run or during it; t-19118) whose team its own
  board does not write (`protocol.invalid_message` `field` `project_id` otherwise; `full`, `local_board_node_id`, `team_version`,
  `removed`, `upserted` for a statement that is not full, names a writer, is at version 0, removes members, or names members that do
  not hold). It is the hub's word, so the node takes it only on the hub link: its local control socket answers
  `protocol.capability_missing` `team.statement.local`, as for `MeshPost`.
  It keeps per project, in `hub-teams.json` in its data folder and on disk before it answers `empty`, the highest team version it took
  (a lower one is `team.grant_refused` `reason` `version`, with `kept_version` and `team_version`, said once in its log), the newest grant version it saw, the last version it saw no grant in force,
  the grant in force as the owner's signed bytes, and the statement's members with their roles (ADR-0169 Amendment A, S3d-3a: a flow's
  give the hub carries is held to the slot's role by them). A grant is kept only when its project is the statement's, its shape holds, it
  names the statement's leader bound to its run, its version is at most the statement's, at least the newest grant version and above
  the last end, the same bytes as a grant kept at that version, and one of the owner's devices this machine trusts vouches for it
  (which renews no trust). A grant refused only for its signature moves the newest grant version to its own, so the grant it replaced
  does not come back; any other grant not kept counts as no grant at that version. The statement is taken either way. Expiry is
  judged at each use (S7c, S8). A file the node cannot read takes nothing (`internal` `incident_id` `hub_teams.unreadable`, said in
  its log); at most 1024 projects (`board.full`). The kept grant is what a carried give is checked against (S8, below).
- **A machine checks a leader's give the hub carries** (t-2128 S8, capability `team.leader_give.target.v1`, the lead's call; no new
  message). A node offers it while its mesh writes teams; `team.leader_give.v1` cannot tell, since a node of 0.3.57 offers that and reads
  no `TaskDispatch.leader_give`. The hub agrees on it since S7c, when it began to carry gives, and gives a leader's task only to a
  machine that agreed on it. A `TaskDispatch` with `leader_give` is never carried out as a person's
  dispatch. ADR-0041's gate runs first, as for any routed dispatch: on a machine whose signed_commands gates typing, a leader's give
  also needs a live person grant covering the target; the owner's team grant does not stand in for it (`approval.grant_required`;
  agora-ac's F1, agent-191's decision). ADR-0155 Amendment B (t-10723): that refusal is also the hub's event **`TeamGiveRefused`**
  (`Event` 142, producer `hub` only: a node that sends one is refused, `protocol.invalid_message` `field` `team_give_refused`) with
  `project_id`, `task_id`, `node_id` and `agent_id` (the target as its machine names it) and `code` (`approval.grant_required`), the
  owner's full windows only and never kept in the view, at most one per project, machine, agent and task in ten minutes (in the hub's
  memory, so a restart may say one once more), written before the leader is answered; the window offers the grant. Then, in order,
  the node refuses:
  - by its policy `team.leader_give`: `off` takes none, `same_machine` (the default) only a give whose grant names a leader on this
    machine, `other_machines` any (`team.grant_refused` `reason` `policy`);
  - a give bound to a node's own board (`protocol.invalid_message` `field` `local_board_node_id`), with no grant (`leader_give`), or
    one that would move a task another agent holds (`replace_claim_revision`);
  - unless the grant is the one in force in the hub's statement it kept, the same signed bytes, and the give's `team_version` is the
    version it kept (`reason` `version`): a forged grant, another grant, an older or newer version, and a give replayed after a
    statement ended its grant are all refused here; when the grant at that version was kept out only because no device this machine
    trusts vouched for it, `reason` `signature`;
  - a grant past its expiry by this machine's clock (`team.grant_expired`);
  - a grant without `give`, or a stamped run other than the grant's bound run (`team.not_leader`);
  - a grant no owner device this machine trusts vouches for any more, checked again without renewing any trust (`reason` `signature`);
  - when the leader runs on this machine, a stamped run it does not run now (`team.not_leader`): that node stamped the run itself, so
    it checks it whole;
  - a target that acts without asking, unless the grant includes such agents (`reason` `skip_permissions`);
  - by the rates, the leader named by its machine (`mesh.rate_limited`), asked last so a give that does not hold never spends them.
  The give then goes as a local leader's give does (`by_user` `leader:<node>/<agent>`, or `leader:<agent>` for a leader on this
  machine): held until it reaches its agent, and dropped with its task given back when a statement ends its grant or it expires
  first. A local client's `leader_give` is held to the same checks.
- **A leader's give on a shared board** (t-2128 S7c; no new message: a `BoardCall` with `tool` `task_give` and `from_run_id`, as S8a's
  `task_checkpoint`, and the hub's `TaskDispatch` with `leader_give`). The leader's node lists `task_give` on a shared project to the
  leader the statement it kept names (with `give`, unexpired by its clock) while the hub agreed on `team.leader_give.target.v1` and its
  own `team.leader_give` is not `off`, and sends the call stamped with the calling run once that run is the grant's bound run. Refused
  there, the hub not asked: its policy `off` (`team.grant_refused` `reason` `policy`), an expired grant (`team.grant_expired`), another
  run (`team.not_leader`). The leader machine's own rates are not asked: the hub's are the writer's.
  `agent` names an agent of the leader's machine, or of another as `machine/agent_id`. Under its lock the hub refuses, in order: a
  board being joined (`team.joining`); no grant in force, a leader other than the grant's on the machine the call came in on (the link's
  identity, never the call's word), a grant without `give` or a stamped run other than its bound run, or a leader the hub's view does not
  show running that run there under the grant's first run (`team.not_leader`); a grant past its expiry by the hub's clock
  (`team.grant_expired`); a target the view does not show running in the project (`mesh.recipient_unknown` `to`); a task not on the
  board (`task.not_found`), or done or held by any agent, the target included (`task.not_open`); a target machine that did not agree on `team.leader_give.target.v1` (`protocol.capability_missing`,
  nothing sent); and last its own rates, 1 give per second per leader and 30 per minute per project, in memory (`mesh.rate_limited`). A
  refusal is the tool's error. Otherwise it sends the target's machine a `TaskDispatch` with `leader_give` (the team version, the stamped
  run, the owner's signed grant), no `by_user`, no `dispatch_ref` (the board's own answer stays an error until it is carried), outside its lock and counted against the node's open requests as a
  handoff is, and waits up to 30 s: the machine's answer is the tool's (`{ task_id, agent, queued, queue_len }`, `agent` as
  `machine/agent_id`, or its refusal unchanged), and no answer in time is `node.offline` (the give may still have been made, and a retry then answers `task.not_open`). The
  leader's node waits 45 s. The claim records no person's provenance, so no acceptance notice is written for a leader's give.
- Golden fixtures: `schema/fixtures/team-grant/` (`TeamGrant`, `TeamGrantSet` grant and end, `CommandRequest.team_grant_set`).
- **Schema supplement** (t-2128, the maintainer's approval 2026-12-06, `docs/reviews/2026-12-06-t2128-schema-supplement.md`), inert
  until t-2128 S7/S8. The hub fills `ProjectTeam.grant` and `TeamChanged.grant`/`grant_ended` for a shared board from S7a on, and sends
  `team_statement` to the machines from S7b on (a node that keeps no statements answers `protocol.capability_missing`
  `team.leader_give.v1`):
  - `ProjectTeam.grant` (5): the grant in force, absent when there is none. Scoped like `AgentSnapshot.first_run_id`: its signature,
    nonce and signer device id go only to the owner's windows, and it is never in an agent's `team_status` or `team_role` answer.
    From this step on, the hub clears `TeamChanged.grant` in the events it sends any window but the owner's full one. The snapshot's
    `ProjectTeam.grant` holds the grant the hub's copy keeps (S7a), scoped the same way: a viewer's snapshot and a scoped window's cut
    never hold it.
  - `TeamChanged.grant` (9), the grant issued or renewed at this version (with `full`, the grant in force), and `TeamChanged.grant_ended`
    (10): the grant ended at this version (Remove, a leader change or unbind, or an expiry the writer saw). This is the writer's audit.
  - `TaskDispatch.leader_give` (8), `TeamLeaderGive { team_version, from_run_id, grant }`: a give the leader made under the grant, absent
    for a person's dispatch. The receiving node checks the owner's signature against its own trusted devices, the stamped run against
    the grant's bound run, and the version and grant against the statement it kept, without trusting the carrier. Only the hub fills it,
    on its own dispatch: from this step on, the hub refuses a client's `TaskDispatch` with `leader_give` set with `auth.forbidden`,
    whatever the client's role, so a run stamp from a client never reaches a node.
  - `CommandRequest.team_statement` (201), one `TeamChanged`, hub to node only: the hub refuses a client's with `auth.forbidden`
    whatever its role, and never forwards one. A full restatement of a shared project's team goes at each Welcome that agreed
    `team.leader_give.v1`, then each change, only to nodes with an agent or checkout in that project, answered `empty`. A node refuses a
    statement below the version it kept, and a grant whose version is not the newest grant version it saw or not above the last end
    version it saw. The supplement was written with 199, which `TaskTransfer` took first; 201 is the next free arm (numbering only).
  - Golden fixtures: `schema/fixtures/team-grant-supplement/`, and `schema/fixtures/v1/` for `TeamLeaderGive`.

### The start grant (ADR-0170, t-5861)

Node step: a node offers `agent.start_grant.v1` and answers `StartGrantSet`, `StartGrantEnd`, `StartedAgentsStop` and the start grants
of `GrantList` where the hub's commands enter, never on its local socket. The hub relays them only from the unscoped owner's session and
only to a node that offers it (`protocol.capability_missing` `capability` `agent.start_grant.v1` otherwise), and agrees on the capability
from its own step (t-5861 step 3). Hub step: a member's (or a scoped window's) `GrantList` answer never shows a machine's start grants
(the owner's, for the whole machine, with their signatures), and a member may not end a grant by an id that is also a start grant's; a
carried `HelperStart` names its asker's project as the hub knows it (below). Window step (t-5861 step 4): the owner's machine card signs
`StartGrantSet` with the window's device (`apps/web/src/net/startGrant.ts`, the same bytes as the vectors), sends `StartGrantEnd` and
`StartedAgentsStop`, and reads the card's lines from `GrantList.start_grants`; offered only for a machine that offers the capability.

- **What it changes.** A machine's owner may let agents start agents on that machine with no card. With a start grant in force for a
  project on a machine, an agent's `agent_start` there (from an agent of the same machine, or carried as `HelperStart` from another)
  never raises a card: the start is either covered and starts at once, or refused with a stable code. A machine with no grant for the
  project keeps ADR-0057 and ADR-0119 as they are (the `agent.start` and `agent.start.remote` cards, a helper grant, a standing
  `RemoteGrant`). A person's own start is `AgentStart` from the window, the TUI or the command line, and does not change.
- **`StartGrant`**: `node_id` (the machine that keeps it, which must be the receiving node), `project_id`, `grant_id` (32 lowercase hex,
  fresh), `who` (`any`: every agent of the project; `leader`: the project's bound leader run, ADR-0155; at least one, sorted, without
  repeats), `kinds` (kind ids, sorted, without repeats: the kinds installed when the owner signs unless the owner chose fewer; a kind
  installed later is not covered), `folders` (full paths on that machine, sorted by their bytes, without repeats: each covers itself and
  every folder below it by the machine's folder identity, ADR-0052; the project's folder there by default), `skip_permissions` (start
  the kind with its option that skips permissions, ADR-0059; on by default), `max_running` (agents running on the machine at once,
  every agent counted, not only the ones the grant started: 1 to 64, 6 by default), `starts_per_hour` (starts under the grant for the
  project in the last hour: 1 to 360, 20 by default; the node keeps them on disk with the grant, so a restart of the node within the
  hour still counts them, and a record of them it cannot read back counts the hour as full), `quota_percent` (a start waits while the kind's plan is at or past this share of its
  window: 1 to 100, 80 by default), `issued_at_ms`, `expires_at_ms` (at most 30 days later, 7 by default), `signer_device_id`,
  `signature` (64 bytes).
- **Signed bytes** (`agora-start-grant-v1`, `agora_protocol::start_grant`): `agora-start-grant-v1`, one NUL byte, then `F(node_id)
  F(project_id) F(grant_id) F(who joined by ",") F(kinds joined by ",") F(F(folder) for each folder, in order) F("1"|"0" skip_permissions)
  F(max_running) F(starts_per_hour) F(quota_percent) F(issued_at_ms) F(expires_at_ms) F(signer_device_id)`, where `F(x)` is the decimal
  byte length of the UTF-8 text, `:`, then the text (`agora_protocol::signing::field`); numbers as canonical decimals. The folders are
  framed one by one inside their field, so no character of a path moves where one ends. ES256 over those bytes. Vectors:
  `schema/fixtures/signing/start-grant-v1.json` (written by a separate implementation).
- **Shape** (`agora_protocol::start_grant::shape`, before any signature): the lists as above, kind ids of 1 to 64 `a-z 0-9 . _ -`
  starting with a letter or digit, at most 64 kinds and 32 folders, each folder non-empty, at most 4096 bytes, with no control character,
  the limits in range and the lifetime at most 30 days (`protocol.invalid_message` `field` `grant`); not past its end
  (`agent.start_not_granted` `reason` `ended`); a signer, a 32-character lowercase hex grant id, a 64-byte signature and an
  `issued_at_ms` within 15 minutes of the machine's clock (`approval.signature_invalid` `approval_id` `start_grant`).
- **Signer rule**: one of the owner's devices the machine trusts, not limited to projects (as for the leader's grant), checked when the
  grant is set and again before every start it covers, without renewing the device's trust; a grant whose device the machine no longer
  trusts is ended (`reason` `ended`).
- **Lifetime on the node**: while the node runs, it also counts the time left at acceptance with a steady clock. A wall clock past the
  signed end refuses starts while it reads that way, but a temporary jump ahead does not erase the grant. A steady end is final: the
  supervision tick writes it once to the node's private file, and a start attempted after it also writes it. On a node restart, the
  signed wall end is read from disk and the steady bound starts from the remaining wall time; a backward correction across a restart
  before the steady end was written can lengthen that grant. A node started while its wall clock already reads past the signed end
  drops the grant as it loads the file; correcting that clock later needs a fresh grant.
- **`StartGrantSet`** (`CommandRequest` 206) carries a grant for the receiving machine; it replaces the one in force there for the
  project and is answered with `CommandOk.start_grant` (97, `StartGrantInfo`: the grant, the agents it started that run now, its starts
  in the last hour). **`StartGrantEnd`** (207) ends the project's grant on the machine; it only narrows, so it is not signed, and no
  running agent stops. **`StartedAgentsStop`** (208): "Stop the agents started by agents", every agent a start grant started on the
  machine for the project, and the agents they started; not signed. `GrantList` lists the machine's grants in
  `GrantListResult.start_grants` (3).
- **A start under it** (node step): a project with a grant in force on the machine decides its agents' starts by the grant alone, never
  by a card. The project is the asking agent's own: a plain folder's subfolder is its own project, while a git checkout's subfolders
  share it, so a helper started in a plain folder's subfolder has no grant for its own starts. The machine checks, in this order, the grant (`who`, the kind, the folder, the end, the signer: `agent.start_not_granted`;
  an asked option that skips permissions while the grant does not skip: `reason` `option`), then its own policy (ADR-0059: `forbid`, or
  `confined_only` when that agent would not be confined, refuses a start the grant lets skip permissions: `agent.start_policy`, with
  `policy` the machine's policy, exactly as an ordinary start of that agent would be refused), then the limits (`agent.start_quota`
  `limit` `plan`, `plan_unknown`, `machine`, `project_hour`, `rate`, with `retry_in_s`). The grant's limits replace the helper limits of
  ADR-0057 for its starts (depth, helpers per agent, starts a minute); the one start at a time per asking agent, the prompt's checks and
  the folder rules stand. `machine` counts every agent running on the machine and the granted starts still launching. **The plan**: the
  machine's own newest reading of the kind's plan windows (its usage file's `[quota]` lines and its status line, as bounded for the hub),
  the highest share over windows that have not reset: none when the kind's manifest reads no plan; `plan_unknown` while an agent of the
  kind has been working on the machine for 10 minutes with no new reading (an idle agent writes none, so idle time never makes a reading
  stale); otherwise the newest reading while its window has not reset (a reading without a reset time only for 10 minutes), and with
  none, no plan limit (the machine and hour limits still hold). A
  covered start launches the kind with the prompt exactly as given as its first turn, with its option that skips permissions when the
  grant says so and the kind has one (a kind without one starts without it), answers the asking agent `{ agent_id, skips_permissions }`,
  and announces `AgentStarted` with `parent_agent_id` (who asked) and `start_grant_id` (41), which the node's ledger keeps across a restart.
  A carried start answers `HelperStartAccepted` with `granted` and the start grant's id. `HelperStart.from_project_id` (17) is the hub's
  word for the asking agent's project: the hub writes it from its own record of the asking agent's running run (as it writes `origin` and
  the chain), in the target's spelling of the project (ADR-0115), and leaves it empty for an asker it does not know as running, whatever
  the asking machine claimed; `who` checks it and the team's bound leader run, and against a hostile hub it is advisory: the
  owner-signed machine, project, kinds, folders, limits and end are the boundary (threat model T130). **Carried starts (2b-3):** the
  asking machine fills `from_project_id` with the asking agent's project as it keeps it (the folded id), which the hub replaces, and
  keeps its own checks (the asker may ask, its depth, its helpers), so under ADR-0170 a project's top agent, its leader, starts agents on any machine.
  The receiving machine takes a carried start only when its own `mesh.remote_helpers` policy allows carried starts at all; then a grant
  in force there for `from_project_id` decides it alone (the asker named `<origin>/<agent>`; `leader` is the team's bound leader run on
  the asking machine), with the grant's limits in place of ADR-0119's helpers per machine and per run, and its refusal code is the
  answer; a start that names no project, or one with no grant here, is ADR-0119's as before. A carried start refused by the checks
  before the grant is chosen (the policy, the folder, the kind, the depth, the prompt) is answered and recorded as on ADR-0119's path,
  whose own limits bound it: it does not count against the grant's refused starts a minute and is no `AgentStartRefused`. The helper's `AgentStarted` names its
  asker by `parent_node_id` and `parent_node_agent_id`, `start_grant_id`, and no `parent_run_id`. The log says each
  start (`AgentStarted` with the grant, and the prompt as every helper's first prompt is recorded, by its SHA-256 when long), each refusal
  (`AgentStartRefused` with its code; the `reason` or `limit` goes to the asking agent, and with t-5916 to the log too).
  **t-5916**: `AgentStartRefused.detail` (5) carries the deciding param (the `reason`, `limit` or `policy` above; at most 32 bytes),
  and the hub's audit row of the refusal says `code:detail` when the detail is a word (`a-z 0-9 _`, at most 32 bytes), else `code`.
  `AgentStarted.parent_run_id` (42) carries the asking agent's run (16 bytes) when an agent on the same machine started it (granted or
  through a card), so the log names the run that asked without deriving it; the node's ledger keeps it across a restart, as
  `start_grant_id`, and a later `AgentStarted` of the agent (a restart, a resume, a take-up) states it again. An asker on another machine
  has no run here: empty. The hub sends `parent_run_id` only to the owner's full window, as `first_run_id`. An asking agent's refused starts are bounded to
  six a minute: past that it is answered `mesh.rate_limited` without the grant being checked, recorded once a minute. A grant that ends
  or is dropped is said in the machine's own log. Without `parent_run_id` (an older node), the asking agent's run is the one its own latest `AgentStarted` names.
- **Error codes**: `agent.start_not_granted` (`reason`), `agent.start_policy` (`policy`), `agent.start_quota` (`limit`, `retry_in_s`);
  `docs/specs/error-codes.md`.

### Flows (ADR-0169, t-6001)

A node offers `flow.v1` while its mesh writes teams (it runs its own board's flows, t-6003 S3b-3c), and `flow.give.v1` and
`flow.check.v1` as its policy `flow = give | give_and_check` says when it dials (each give and check reads the policy again); the hub
agrees on all three and publishes them to windows (`NodeSnapshot.capabilities`), which offer a flow on a machine's own board only where
that machine runs flows. The hub refuses `FlowEnable` and `FlowStop` from anyone but the unscoped owner (`auth.forbidden`). One that names no machine is the
hub's (ADR-0169 Amendment A, S3d-1a): for a project its shared board writes, it takes the statement as a node's board does (the next
team version, the flow read and runnable with To do and Blocked and the project's Review, every slot bound, a bound agent a member of the
team, the signature of a device the owner registered on this hub: `approval.signature_invalid` `approval_id` `flow` otherwise), sets the
flow on the team, stores it with the board and records `FlowChanged` (`REPLACED` for the flow it replaces, then `ENABLED`; `STOPPED` on
the owner's Stop, `flow.not_enabled` for any other flow or one task's run); any other project's is `protocol.capability_missing`
`capability` `flow.v1`. It runs the flow (S3d-2b, `docs/specs/flows.md`), each step stored with its card change and its `FLOW_STEP`
history, gives its tasks to machines that agreed on `flow.shared.v1` (S3d-3b; the router sends a `TaskDispatch` with `flow_give` to
no other), and offers `flow.v1` in the unscoped owner's `Welcome` only (S3d-5, t-6476), the word that window offers the shared
board's Flow page by; a machine's own board goes by that machine's `flow.v1`. A node's own board's goes only to a node
that agreed on `flow.v1`. A node told everything again (a new link, or team changes dropped) states each kept flow
as it stands in a `FlowChanged` after the teams. A client's `FlowCheckRun` is never forwarded, whoever sends it: it is the writer's own
request. The TOML format of a flow is `docs/specs/flows.md`.

- **`FlowStatement`** (flow.proto): the owner's signed statement that enables one flow for one project (decision 5). `project_id`
  (folded, ADR-0115), `name` (the flow's `name`), `flow` (its TOML bytes exactly as signed, at most 64 KiB), `flow_sha256` (32 bytes: the
  flow's version), `bindings` (`FlowRoleBinding`: each `slot` of the flow bound to a team `role` or to one `agent` by its identity with
  its first run; sorted by slot, without repeats), `budget` (`FlowBudget`: `tasks` 10, `steps_per_task` 50, `checks_per_hour` 20 by
  default, zero meaning the default; at most 100, 500 and 120), `include_skip_permissions` (decision 3, as ADR-0155's grant: without it
  the flow never gives work to an agent that acts without asking; it only narrows), `team_version` (the version the statement makes, the
  expected one + 1), `issued_at_ms`, `expires_at_ms` (the flow's wall time: at most 24 hours later), `nonce` (32 lowercase hex, fresh),
  `signer_device_id`, `signature` (64 bytes), and from ADR-0169 Amendment D `replaces_flow_sha256` (14; see "Several flows" below).
- **Signed bytes** (`agora-flow-enable-v1`, `agora_protocol::flow`): `agora-flow-enable-v1`, one NUL byte, then `F(project_id) F(name)
  F(hex flow_sha256) F(bindings) F(tasks) F(steps_per_task) F(checks_per_hour) F("1"|"0" include_skip_permissions) F(team_version)
  F(issued_at_ms) F(expires_at_ms) F(nonce) F(signer_device_id)`, where `F(bindings)` frames each binding in order as `F(F(slot)
  F("role") F(role word))` or `F(F(slot) F("agent") F(node_id) F(agent_id) F(hex first_run_id))` (role words `leader`, `developer`,
  `reviewer`, `communications`, `board_keeper`), a budget limit of zero is signed as its default, and `F(x)` is as for the start grant.
  The flow's bytes are signed through their hash: a checker hashes `flow` itself and compares it with `flow_sha256`. ES256 over those
  bytes. Vectors: `schema/fixtures/signing/flow-enable-v1.json` (written by a separate implementation).
- **Several flows** ([ADR-0169 Amendment D](../adr/0169-flows-how-a-projects-work-moves.md#amendment-d-several-flows-per-project-t-11088),
  capability `flow.many.v1`; the schema step, t-11088: named; the hub agrees on it from its window step (b3c), a node with a mesh offers
  it from its node step, b4c; from t-11088 c3 the hub publishes a machine's word to windows (`NodeSnapshot.capabilities`) and offers its
  own in the unscoped owner's `Welcome` beside `flow.v1`, which only lets a window offer the choice: each enable is still checked by its
  writer as below).
  A project keeps up to 8 flows in force (`agora_protocol::flow::MAX_FLOWS_IN_FORCE`). `FlowStatement.replaces_flow_sha256` (14) is
  read only under the domain `agora-flow-enable-v2`, whose bytes are `agora-flow-enable-v2`, one NUL byte, the v1 fields above, then
  `F(hex replaces_flow_sha256)` (`flow::message_v2_of`; vectors `schema/fixtures/signing/flow-enable-v2.json`, written by a separate
  implementation). The domain the signature holds in gives the meaning (`flow::enables`, v2 tried first): v2 with the field empty adds
  the flow beside the ones in force, v2 with 32 bytes replaces the flow in force with that hash, and a v1 signature replaces every flow
  in force, read only with the field empty (no v1 signer sets it, so a v1 signature beside a hash is refused as a bad signature). A
  field neither empty nor of 32 bytes fails the shape (`protocol.invalid_message` `field` `flow`). So a hub cannot turn a replacement
  into an addition or back, nor add a hash to a v1 statement: each signs other bytes and holds in neither domain. A flow added beside
  8 in force is refused with `flow.too_many` `limit`. A window signs
  v2 only for a writer that agreed `flow.many.v1`, and offers adding beside only where every machine with the project's agents agreed
  it too. A new flow whose `take` steps could take another flow's cards (the same column, and the same `label` or either without one;
  a flow it replaces is not compared) is refused with `flow.overlap` `flow` `step`, by the writer and by each node. A window that sets
  `Subscribe.many_flows` (6) gets every `FlowInForce` of a board in `Snapshot.flows`, the others first in the order enabled and the
  flow enabled last after them, each with its own `use`; another gets only the flow enabled last on each board (when it ends, the
  newest of the others takes its place). ADR-0185's pinned enable stays a v1 statement inside its own domain, so it replaces every flow
  in force, and one with a replaced hash is refused (`protocol.invalid_message` `field` `flow`). The hub, writing a shared board, adds
  or replaces a flow only where every machine online that runs one of the project's agents agreed `flow.many.v1`, and at least one does
  (`protocol.capability_missing` `capability` `flow.many.v1` otherwise); the flows in force whose run was stopped or expired (not one
  paused at its budget) leave the team with it, each told `REPLACED`, as is the flow replaced, before the new one is told `ENABLED`. It
  gives and checks for any flow but the one enabled last only on a machine that agreed `flow.many.v1`: an older machine knows only
  the flow enabled last. With a team statement it relays to a machine that agreed `flow.many.v1` every flow in force, in the order
  enabled and each as the owner signed it (one stopped or expired as its `FlowStop`, one paused at its budget as its enable), and to
  another the flow enabled last only. Such a node keeps each flow under the key `many_projects` of `hub-teams.json`, which an older node
  refuses: a statement replacing a flow it does not keep is taken as an addition only when newer than every flow kept, the same flow at
  the same or an older version changes nothing, a flow stopped or replaced stays ended at its version (`flow.stale_version` when relayed
  again as it was), and a v1 statement replaces every flow, nothing older coming back. Each give and check is judged against the flow
  its hash names (another flow kept but not that one: `flow.stale_version`).
  The machine carries out one project's team statements, enables and stops one after the other, in the order they came, also across a
  new link; another project's never wait for them.
- **Shape** (`agora_protocol::flow::shape`, before any signature): the names and project as above, a flow of 1 byte to 64 KiB, a 32-byte
  hash, bindings sorted and each bound (a role other than unspecified; an agent with ids and a 16-byte run), at most 32 bindings, the
  budget within its caps, a team version, and a lifetime of at most 24 hours (`protocol.invalid_message` `field` `flow`); not past its
  end (`flow.not_enabled`); a signer, a nonce of 32 lowercase hex characters, a 64-byte signature and an `issued_at_ms` within 15 minutes
  of the checker's clock (`approval.signature_invalid` `approval_id` `flow`).
- **`FlowEnable`** (`CommandRequest` 214: `statement`, `expected_team_version`) enables the flow at the next team version; it replaces a
  flow in force for the project (`FlowChanged` `REPLACED` for the old one). **`FlowStop`** (215: `project_id`, `flow_sha256`, `task_id`)
  stops the flow, or with a task id that task's run only: no new step starts; work already given stays with its agent; a running check is
  ended and its result dropped. Not signed: it only narrows. With several flows in force, `flow_sha256` names the one stopped,
  also when it is paused at its budget; one
  with no hash (an older window's) stops every flow in force, one paused at its budget included, and may not name a task. Both are answered with `CommandOk.flow` (102, `FlowInfo`: the flow's name,
  hash, team version, `FlowState` and end).
- **`FlowCheckRun`** (216, the writer to the task holder's machine: `project_id`, `flow_sha256`, `step_id`, `task_id`, `agent_id`,
  `run_id` 16 bytes fresh per request, and the `statement` in force). The node runs the check only under its own policy
  (`flow = give_and_check`, else `flow.policy_off` `policy`), after checking the statement itself: the shape, the hash of `flow`, the
  owner's signature against its own trusted devices, and that it is the flow in force at the team version it keeps (`flow.stale_version`
  otherwise). It runs only the `argv` of the `check` step `step_id` read from the signed TOML, never a command from the request, in the
  agent's checkout (`flow.check_refused` `reason` `signature`, `expired`, `step`, `checkout`, `busy`, `confinement`, `start`,
  `replayed`), no more of the project's checks an hour than the statement's `checks_per_hour` by its own count (`flow.budget_spent`
  `limit` `checks`), and answers **`FlowCheckResult`** (`CommandOk` 103: `run_id`, `outcome`, `has_metric`, `metric`, `exit_status`, `output_tail` of at most
  4 KiB with the node's known secret values replaced, untrusted text), or `flow.check_timeout` `limit_s`. The writer takes one result
  per `run_id`, from the machine it asked, once. For a shared project (ADR-0169 Amendment A decision 4) the hub's request is taken only
  on a link that agreed `flow.shared.v1` (the router sends one to no other, S3d-4b): the flow in force is the owner's statement the node keeps from the hub's relay, and the holder
  (`checkout`) is the agent this node recorded giving the task to under that flow (decision 2's record), never the hub's board.
- **`FlowCheckEnd`** (233, [ADR-0191](../adr/0191-a-paused-flow-run-ends-its-running-check.md), capability `flow.check_end.v1`; the
  writer to the machine it asked to run a check: `project_id`, `flow_sha256` 32 bytes, `run_id` the `FlowCheckRun`'s 16 bytes). The
  writer no longer waits for that check (the run paused, was stopped or replaced, or the check was counted lost). The node ends only
  its running check with exactly that `run_id` for that project and flow (its process group, as a Stop does; no result is sent), takes
  it only from its hub's link and under its policy `flow = give_and_check`, and answers an empty `CommandOk`, an unknown or finished
  `run_id` too. Not signed: it only narrows. A client's is never forwarded, whoever sends it (`auth.forbidden`), and the router sends
  it only to a node that agreed `flow.check_end.v1`. An ended check is never a pass: "not signed, it only narrows" holds only because
  no result is sent for it, so whichever side writes the board (the hub, or a node for its own board) counts that check as lost or not
  passed, never as success (agent-249's read). Named in the schema step (t-11005); a node with a mesh offers it while its policy is
  `give_and_check` (the node step). The hub agrees on it (the hub step): on its flow runner's tick it ends, once, each check it sent and
  had no answer to that no run waits on any more, on a machine that agreed; a machine whose link is down keeps its checks until the
  hub's wait for them ends, so a check lost with its link is ended once the machine is back. In memory only: after a hub restart a
  check out runs to its end there, as before.
- **`FlowChanged`** (`Event` 132): the writer's audit of a flow `ENABLED`, `STOPPED`, `BUDGET_SPENT`, `EXPIRED` or `REPLACED`, with the
  person and device who did it (empty for the writer's own change) and, when enabled, the statement in force. It goes where its board
  goes (a machine's own board to the windows holding that project on it, the hub's shared board to the windows that opted in). As for
  the leader's grant, the statement and the person and device who changed it go only to the owner's full window; every other window gets
  the change without them (t-6005).
- **`Snapshot.flows`** (19, `FlowInForce`, t-6005): each board's flow in force, so that a window that opens later knows it:
  `local_board_node_id` (1, the board's writer, empty for the hub's shared board) and `change` (2, the writer's last `FlowChanged` that
  left the flow `ENABLED`, or `BUDGET_SPENT` with the statement it was enabled with). A `STOPPED`, `EXPIRED` or `REPLACED` change of
  that version removes it; one of another version leaves it. Scoped and cut as the live `FlowChanged`. The hub keeps it in memory,
  rebuilt from the log.
- **A flow's use** (ADR-0176): `FlowUse { tasks_taken = 1, checks_this_hour = 2 }`,
  the numbers the writer pauses the flow at, bounded by the budget the owner signed. **`FlowUseChanged`** (`Event` 138, capability
  `flow.use.v1`, gated: `gated_events::GATED`): `project_id`, `flow_sha256` (exactly 32 bytes, the flow in force) and `use`, written by
  the board's writer (the hub for a shared project, producer `hub`; the node for its own board) whenever either count changes, a check
  leaving the hour included, at most once a flow every 5 s with the last count always sent, and only on a link that agreed. Scoped as
  `FlowChanged`, of which it carries nothing. **`FlowInForce.use`** (3): the writer's latest `FlowUseChanged` for that board and
  `change.flow_sha256` since the `FlowChanged` that enabled it (any enable, the same version again included, starts it at zero); absent
  when the writer has said nothing. A window that is not told shows no count: "up to 20 checks an hour", and the tasks counted from the
  cards. The hub keeps a `FlowUseChanged` only when its `flow_sha256` is exactly 32 bytes and names the flow in force on that writer's
  board (`View::flow_use`, keyed as `View::flows`), and drops any other: a node's counts are for display, so one never makes a flow in
  force. A pause keeps the count, the flow's end takes it. The hub agrees on `flow.use.v1` and a node offers it. Each writer tells a flow
  in force (enabled, or paused with its budget spent) after its runner's pass, from the same hour the runner keeps the budget with
  (`flow_drive::UseTold`, `wire_use`); a node states each flow in force's use as it is then, zero included, right after each flow a
  restate states, since the hub starts the count again on every enable it is told. Golden fixtures:
  `schema/fixtures/flow-use/`. A window applies a count only under the flow it holds in force on that board, by the same hash, while
  it is enabled or paused with its budget spent; a stop, an end or another flow takes it (`apps/web/src/net/flowRun.ts`).
- **`TaskSnapshot.flow_run`** (18, `TaskFlowRun`): a card's place in a flow: the flow's `name` and `flow_sha256`, the current `step_id`,
  `loop_count` (how many times the task went back along a loop edge in this run), `last_note` (the last edge's note, at most 1 KiB,
  untrusted) and `state` (`RUNNING`, `WAITING`, `PAUSED`, `ENDED`). Absent when the task is in no flow.
  `paused_why` (7, ADR-0169 Amendment E) says why, only while `state` is `PAUSED`, as one stable word and never as text for a person:
  `tasks`, `steps`, `checks` (that part of the budget is spent), `expired`, `lost` (a check's answer will not come), `stopped`,
  `inconsistent`, `refused`, and for a check the machine refused, its reason: `confinement`, `checkout` or `start`; since 2026-12-30 also
  `untaken` (the machine of a check never took the flow, shared board only), `not_allowed` (the agent's machine no longer lets the flow give
  it work), `earlier` (the agent's machine runs an earlier version that takes no work back from Review, shared board only) and `timeout`
  (the check ran past its time limit and was ended; it may have made changes). The run's writer
  states it: the node on its own board, the hub on a shared one. Empty or a word the reader does not know: the cause is not known, and
  a window says only that the flow is paused, so there is no capability for it. What stopped the whole flow
  is said before what its run waits for (a stopped flow says `stopped`).
  A refused check's reason is kept beside the stored run, never in it, so an older release still reads the board: on a node in
  `local-task-board-pauses.json`, bound to that one pause, on the hub as `refused_why` beside the flow's `run`. Without it: `refused`.
- **`LocalTaskBoardRow.flow_run`** (12, `TaskFlowRun`, t-6003 S3b-3c): the same for a card of a machine's own board, filled by its node
  for the task a flow has in hand and the review task it made for it; the hub carries it into that card's `TaskSnapshot.flow_run`, and a
  change of the run sends the card again. `state` is `RUNNING` while a give or a check is out, `WAITING` at a step or a `wait`, and
  `PAUSED` for a run waiting for the owner or a flow stopped, spent or expired. `last_note` is the last edge's note, then, after a blank
  line, the check's output tail when that edge keeps it (redacted by the node), cut to 1 KiB. `note` (8) and `check_output` (9) are the
  same two parts apart, as `last_note` holds them (t-13522). `paused_why` is the node's word. A row from
  an older node has none.
- **`TaskChanged.flow_run`** (7, `TaskFlowRun`, ADR-0169 Amendment A): the same for a card of a shared project's board, as the hub's
  flow stands after the change, for the task the flow has in hand and the review task it made for it. Set by the hub only; a node's
  `TaskChanged` never carries it, and a client takes it only from the hub's. Absent when the card is in no flow, so an older hub's
  change, which never has it, shows none. The hub sets it on every change of the board it stores (`Hub::store_board`), and when the
  run moved with no change of the card it states the card again at the end of that store, never a card its view has no row of. A hub
  `TaskChanged` whose every field but `flow_run` equals the change the card as the reader holds it would make, and whose `flow_run`
  differs (absent included, for a card that left the run), is such a restatement: it moves the card's run only, never its claim
  revision (a checkpoint, a transfer or a handoff held to it stays). A field `TaskChanged` gains later is compared too. The hub reads what it last
  stated from its view, so a restart states nothing again. A scoped window that sees the card gets it whole; `last_note` is untrusted
  and drawn as plain text. `paused_why` is the hub's word and part of what is compared, so a cause that changes states the card again.
- **A shared project's flow** (ADR-0169 Amendment A, t-6269 schema step; the hub runs it from the S3d build steps):
  - **`flow.shared.v1`**: a node takes part in a shared project's flow, which the hub runs. It keeps the owner's statement the hub relays
    (`FlowEnable` and `FlowStop` for that project, vouched by its own trusted devices, never below the team version it keeps), checks a
    flow's give against it, and runs that project's `FlowCheckRun` only for the holder it recorded from the flow's give it delivered.
    Offered under the policy `flow = give | give_and_check`; the hub sends a shared project's flow, gives and checks only to a node that
    agreed on it. Offered by a node with a mesh under that policy, never in its fixed list, and agreed on by the hub since S3d-4c.
  - **The relay** (S3d-1b): after the team statement to such a node, once the node answered it (at each change and at its Welcome), the
    hub sends the owner's own `FlowEnable` (the signed statement, `expected_team_version` one below its version) while the flow is
    enabled, or its `FlowStop` once stopped. The node takes them on a link that agreed `flow.shared.v1` only, for one of its projects
    whose team the hub writes, and keeps the statement beside the team in `hub-teams.json`: the shape the writers hold it to (at the time
    it was signed), a trusted device of the owner, the hash, the expiry by its own clock, a team version not above the kept team and not
    below the kept flow (`flow.stale_version`; another statement at the kept one's version is `protocol.invalid_message` `flow`). A
    stop naming the kept flow drops it, and a flow replaced or dropped ends its checks running there. A check, with everything it started, also ends when the node itself ends, however it ends (a stop, a kill, a crash): Linux and macOS through the platform's parent watch (`end_with_parent`: the check's process group is told `SIGTERM` once the node is gone), Windows through the check's job, which closes with the node. Agents and the terminal holder are not bound so: they outlive the node. A client's `FlowEnable` or
    `FlowStop` naming a machine for a project the hub's shared board writes is refused (`protocol.invalid_message` `field`
    `target_node`), so no node keeps a flow the hub did not take.
  - **`TaskDispatch.flow_give`** (10, `FlowGive`: `flow_sha256` 1, the flow in force; `slot` 2, the give step's role slot;
    `team_version` 3): the flow's give, set only by the hub beside `by_user` `flow:<name>`. The node checks it against the statement it
    keeps (its policy, the hash, the expiry by its own clock, the agent bound to the slot and running in the project, skip permissions,
    the routed-command gate), never against the hub's text; one carried with `leader_give`, `leader_transfer` or a non-zero
    `replace_claim_revision` is refused. The hub refuses a client's dispatch carrying one, whatever its role (`auth.forbidden`). The
    node's checks are built (S3d-3a, `control/hub_flow_give.rs`), in this order: malformed beside a leader's give or hand-on, a claim to
    replace, a node's own board or a hash not 32 bytes (`protocol.invalid_message` `field`); the policy (`flow.policy_off` `policy`
    `off`); a flow kept (`flow.not_enabled`) with that hash at the team version kept (`flow.stale_version`), not expired and still
    vouched for (`flow.not_enabled`, `approval.signature_invalid`); the agent known to this node's ledger and running in the project
    (`agent.not_found`), bound to the slot, as named in the statement or a member of the kept team in the slot's role, by its first run
    (`protocol.invalid_message` `field` `agent_id`); one that acts without asking only with `include_skip_permissions` (`flow.policy_off`
    `policy` `skip_permissions`); then the machine's flow rates (`mesh.rate_limited`). It then goes as a flow's give on a node's own board
    does (`by_user` `flow:<name>`, taken back with its flow), through the shared board's claim with the hub's `dispatch_ref`, and the
    node records it (task, agent, flow) beside the kept flow, dropped with it. A node that has no carrier of gives answers
    `protocol.capability_missing` `capability` `flow.shared.v1`.
  - **`TaskHistoryKind.FLOW_STEP`** (20, t-6003 Q1): a step the flow in force took on the task, written by the board's writer: the
    actor `flow:<name>`, for the person who enabled it; `text` the step, why (the check's outcome or the board fact) and the loop count.
- **A flow's message to the person** (ADR-0169 Amendment B, t-6526; capability `flow.person_message.v1`: the hub agrees from its hub
  step, a node offers it from its node step):
  - **`Event.flow_person_message`** (140, `FlowPersonMessage`: `project_id` 1, `flow_sha256` 2, `task_id` 3, `step_id` 4, `at_ms` 5):
    a node's driver took a `message` step with `to = "person"` on the node's own board. It names the step and carries neither its text
    nor a recipient. Gated (`gated_events::GATED`): a node sends its body only on a link that agreed. No window gets it. The hub takes it
    only when the flow it holds in force for that writer and project has that hash, the statement's bytes hash to it and its signature
    still holds with that device's key on this hub (a device it does not know, or revoked, drops it), and `step_id` is such a step of
    that statement's TOML; the text is that step's `text`, the recipient is the person whose device signed the statement on this hub,
    and `task_id` must be 1 to 64 of `A-Z a-z 0-9 . _ : -`. An `at_ms` more than 5 minutes past the hub's clock is dropped, and at most
    60 are kept per machine, project and step in an hour. Anything else is dropped and logged (`agora_hub::hub::flow_person`).
  - **`PersonalNoticesPageResult.flow_messages`** (3, `FlowPersonNotice`: `notice_id` 1, `project_id` 2, `task_id` 3, `flow_name` 4,
    `text` 5, `created_ms` 6): the person's flow messages in the same page as their notices, the cursor running over both lists in one
    order and `limit` counting both. `notice_id` is stable over the writer, project, hash, task, step and `at_ms`. At most 50 per
    person, apart from the 50 accepted-task notices, for 30 days, counted in the hub's 10,000 notices. The text is the step's own, at
    most 1,024 bytes, plain text. The hub's own runner writes the same row for a shared project's flow, for the person who enabled it,
    in the step's own commit; either way `PersonalNoticesChanged` tells that person's windows.
- **Error codes**: `flow.not_enabled`, `flow.budget_spent` (`limit`), `flow.policy_off` (`policy`), `flow.check_refused` (`reason`),
  `flow.check_timeout` (`limit_s`), `flow.stale_version`; `docs/specs/error-codes.md`.

### Work a shared folder holds too long (ADR-0173, t-5974)

Capability `workspace.held_notice.v1` (schema step; a node offers it from the node step 2a while its policy's `workspace.held_notice`
is `on`, the default, and the hub agrees from its step). `Event` 133 is gated (`gated_events::GATED`): a hub that did not agree gets it
without its body. A *shared folder* is a selected folder (ADR-0052, not a worktree the node made) in which the node runs two
or more agents now, or ran two or more in the last 2 hours. Every 5 minutes the node looks at each one (`git status --porcelain=v1 -z
--untracked-files=all` and `git rev-list --count @{upstream}..HEAD`, through its bounded git runner) and keeps, on its own clock and in
memory only, when each changed path no live lease of the project covers was first seen so, and when the folder was first seen ahead of
its upstream. A path or a run of commits is *held* once that passes the threshold (`workspace.held_after`, 2 h by default, 30 min to 24 h).

**The node step (2a, `crates/agora-node/src/held_watch.rs`, the pure clocks in `agora_core::held`).** The policy words:
`workspace.held_notice = on | off` (any other value, and an unreadable policy file, are `off`, a line not understood) and
`workspace.held_after = <n>m | <n>h` (from `30m` to `24h`; any other value keeps 2 h and is a line not understood). With it off the node
looks at nothing and offers nothing. Every 15 s the node notes which selected folders are shared; each one is looked at every 5 minutes
on a thread of its own. Git's paths (relative to its checkout's root) are made relative to the folder by its `rev-parse --show-prefix`,
which a lease path is too, and a rename counts by its new name; `rev-list` failing (no upstream, no commit) counts 0. The leases of each
of the folder's projects are asked the way an agent of that project on this node routes its own `workspace_status`: this node's broker
for a project that lives on this machine only, the hub's board for a shared one; both sides are folded as leases compare. A look that
cannot be told changes no clock: git out of time (10 s) or failing, no agent of the project running on this node, the hub not asked,
or a shared project's view listing 20 leases (all it ever lists) or a path it may have cut (512 bytes). The event is recorded only
while the connected hub agreed; a newly agreeing hub hears each holding folder's state at once, a holding folder is said again each
time the older of its clocks crosses another threshold (so a hub can drop what was not said again within two thresholds), and a folder
no longer shared says once that it holds nothing. For a project on this machine only the node delivers the notice into its own broker
as the hub's would arrive (origin `hub`, from `workspace`, kind `message`), to the project's bound leader when it runs on this node,
else to every agent running in that folder; its body is JSON data, `{"workspace": "held", folder, held_paths, first_paths,
oldest_held_ms, ahead_commits, ahead_since_ms, threshold_ms, agents_working_here}`, each listed path's control characters and hidden
characters (bidi overrides, zero-width marks) escaped (`\u{1b}`).

**The hub step (2b, `crates/agora-hub/src/hub/held_notices.rs`).** The hub agrees on `workspace.held_notice.v1`, so it keeps Event 133's
body from a link that agreed. Its view keeps the latest event of each folder that holds (`View::workspace_held`, keyed as the folder's
workspace): an all-zero event, or a new process of that node (its clocks start again), drops it, and a forgotten machine's are hidden as
its workspaces are. Every minute, off the runtime's threads, each kept folder whose project's board is in use (the rule a node's own
board calls are answered by: two online machines, or a task not done or a lease not ended, the board restored first) and whose event is
no older than two thresholds is given to the same tracker the node uses (`agora_core::held::NoticeTracker`). When it says so, a hub
`MeshPost` (origin `hub`, from `workspace`) carries the same JSON body as the node's own notice to the project's running leaders, else
to the running agents the event names, each only on a machine that agreed on `workspace.held_notice.v1`. On a project that lives on
one machine the hub says nothing (its node does), so a folder's work is told once, by one of them. The event's times are its node's
clock and the hub compares them with its own: clock skew between the machines shifts "no older than two thresholds" by that much,
which is small against a threshold of 30 minutes or more.

- **`WorkspaceHeldChanged`** (`Event` 133), recorded by the node on a link that agreed on the capability, when a folder's held state
  changes (it starts holding, the held path count changes, the oldest age crosses another threshold, the ahead count changes, or it stops
  holding), at most one per folder every 5 minutes: `workspace_id`; `held_paths` (counted past 2,000, not listed); `first_paths`, the
  first 10, sorted, each at most 200 bytes, relative to the folder; `oldest_held_ms` and `ahead_since_ms`, times on the node's clock in
  ms since the epoch (the event's own `at_ms` minus one is its age); `ahead_commits`; `threshold_ms`; and `agent_ids`, the agents running
  in the folder now (never owners: nobody is said to have left the work). All zero (`held_paths`, `ahead_commits`) says the folder holds
  nothing any more. It is seen as the workspace's other events are, by the owner and the project's members.
- **`Snapshot.workspace_held`** (20, ADR-0176): the hub's latest `WorkspaceHeldChanged` of each folder that still
  holds (an all-zero event, or a new process of its node, drops it), `workspace_id` in the snapshot's own form (`<node>/<local id>`, as
  `Snapshot.workspaces`), its times on the folder's node's clock as the live event's, scoped as the live event: only the folders the
  window sees (one rule, `Scope::held_seen`, for both), fitted to the frame as `Snapshot.workspaces` is. Empty from an older hub, whose windows show held work from the folder's next event. Golden fixture:
  `schema/fixtures/flow-use/agora.v1.Snapshot.workspace_held.json`.
- **The notice** (the node and hub steps): an ordinary hub `MeshPost` (origin `hub`, from `workspace`), or the node's own broker's post for
  a one-machine project, to the project's running leader, else to every agent running in that folder: one when a folder starts holding,
  then every four thresholds for unchanged work (eight hours by default, ADR-0173 Amendment A). Any observed change in the counts,
  path sample or start times restores the one-threshold interval from the last notice, even if the change is later undone.
  An earlier notice needs half a threshold since the last one, no other earlier notice in the last threshold, and either at least twice
  the held paths and ten more, or more commits ahead (Amendment B). A newly running leader
  hears on the next tick without resetting the folder's reminder clock. Clearing the folder resets the clock silently.
  The agent's broker files it as `workspace_held`: it is read with the inbox and neither counts as unread nor wakes an idle agent.
  Event refreshes and the two-threshold freshness check stay the same. No new command, error code or `MeshPost` field.

### A task handed on at a checkpoint (ADR-0156 slice 3, t-3205)

Capability `task.transfer.v1`, offered by the hub and by a node that writes a board of its own (S5). Built so far: the owner's
`TaskTransfer` of a task on a node's own board, to an agent of that same node. The hub forwards it only to the node it names in
`local_board_node_id`, from the unscoped owner (members and viewers get `auth.forbidden`), and refuses it before it leaves:
`protocol.invalid_message` `field` `target_node` when the request is addressed elsewhere, `target` when the target agent is not that
node's, `local_board_node_id` when the hub knows the project's node-local writers and that node is not one, and
`protocol.capability_missing` when the node did not agree on `task.transfer.v1`. The owner's `TaskTakeBack` naming a node's board
(S6) goes on to that node in the same way and with the same refusals but `target` (it names no agent). The hub answers the
unscoped owner's `TaskTransfer` of the shared board itself (S8b; members and viewers get `auth.forbidden`, and one aimed at a machine
`protocol.invalid_message` `field` `target_node`): see the shared board's writer below. It answers a client's `TaskCheckpointProbe` with `auth.forbidden` whatever its role (only the hub sends one, to a
node). A node answers `TaskCheckpointProbe` before any idempotency match (S8b): it names an agent of that node, in that project
as its ledger shows it, not ended, run by the supervisor now, with a checkout (`protocol.invalid_message` `field` `project_id`,
`agent_id` or `checkpoint`, the last for none, more than 16 commits, or neither a commit nor a branch), runs at most one per project
at a time (another meanwhile is `mesh.rate_limited` before it looks, T119), and answers what the
read-only look in that checkout found, a look that fails being `NOT_REACHABLE` with nothing named missing; a node of 0.3.57 answers
`protocol.capability_missing`. A node refuses with `protocol.capability_missing`, before any idempotency match, a
`TaskTransfer` of the shared board or one sent while it writes no board of its own. Its own board's transfer is refused with
`board.unavailable` when `local_board_node_id` names another node. The node vouches only for its own facts: the target names this node;
its ledger shows that agent with that first run in that project; and the supervisor runs it under `target_run_id` now, with a checkout
(`protocol.invalid_message` `field` `target` or `target_run_id`). The hub lists `task.transfer.v1` in the `Welcome` of the unscoped
owner's windows only (S9), and beside it `task.transfer.shared.v1` once the hub hands on a shared-board task itself (S8b). A window
offers a hand-on by the card's board, never by `task.transfer.v1` alone: it offers the shared board's hand-on only where the hub lists
`task.transfer.shared.v1`, and reads `protocol.capability_missing` naming a `task.transfer` word as "not yet" and any other as the
target's machine needing an update. A node board's card in a window's snapshot carries its `checkpoint` and `last_transfer`
where the row's own events go. `agora task checkpoint` shows them; `agora task transfer` sends one `TaskTransfer` at the checkpoint's
claim revision, to the target's `first_run_id` and live run, under an id it prints first with that claim; `--id` with `--claim`
repeats that same request (from the printed values, never from the card, which has moved on once it went through), so the node
replays its first answer. The build plan is `docs/reviews/2026-12-06-t3205-checkpoint-transfer-plan.md`.

- **`TaskCheckpoint`**, the holder's record on its task at one claim revision: `summary` (its untrusted words, at most 2048 bytes),
  `commits` (full object names, 40 or 64 lowercase hex, at most 16), `branch` (a git branch name, at most 200 bytes), `paths`
  (project-relative, in a lease's spelling, at most 64), `claim_revision`, `written_at_ms`, `holder_agent_id`, `leases_released`, and
  `check`. It names at least one commit or a branch. Only the holder's current run writes it, at the current claim revision; any change
  of the claim clears it. Carried in `LocalTaskBoardRow.checkpoint` (9) and `TaskSnapshot.checkpoint` (15), and on the shared board by the hub's
  `TaskCheckpointChanged` event (127, absent `checkpoint` = cleared) with history kind `CHECKPOINT` (14).
- **`TaskCheckpointCheck`**, written by a node, never by the holder: `node_id`, `checked_at_ms`, `reach` (`REACHABLE`, `NOT_REACHABLE`,
  `NOT_CHECKED`) and `missing` (the first commit or branch the target's checkout does not hold). The look is read only, from what the
  checkout already holds; a fetch runs only under the target node's own `task.checkpoint_fetch` (`off` by default), with the hardened
  runner, `protocol.allow=never` except `https` and `ssh`, no submodules, tags or hooks, a deadline of its own (3 s, 10 s on Windows,
  `agora_platform::GIT_FETCH_DEADLINE`), the branch's configured remote only, and into a private ref namespace, so the person's refs never
  move. A failed fetch is `NOT_REACHABLE`, with no retry. The look itself has one deadline for all its Git starts (3 s, 4 s on Windows,
  `GIT_LOOK_DEADLINE`, where a process start costs far more).
- **`TaskTransfer`** (`CommandRequest` 199), from the owner or (through its node) a leader whose grant holds `move_on_quota`:
  `project_id`, `task_id`, `transfer_id` (16 random bytes; all zero is refused), `claim_revision`, `target` (`TeamAgentIdentity`),
  `target_run_id` (the target's live run) and `local_board_node_id` (the node whose own board holds the task; empty for the shared
  board). One transaction at the board's writer: the claim revision compares, the holder's checkpoint at that revision has a reachable
  check, and the holder agent holds no live lease in the project; then the holder's claim ends, the target's run claims the task, the
  transfer is recorded (`TaskTransferRecord` in `LocalTaskBoardRow.last_transfer` (10) and `TaskSnapshot.last_transfer` (16); history
  kind `TRANSFERRED` (15) on the shared board), and the target's prompt carries the whole checkpoint in its own untrusted block, with
  fixed lines that uncommitted work may remain on the source machine (and, when the target shares the holder's checkout, that the
  holder's uncommitted files are there too). The old holder gets a fixed notice that its claim ended; its later `task_checkpoint`,
  `task_complete`, `task_release` and `handoff` on the task are refused at the old revision. Answered with `CommandOk.task_transfer`
  (91), `TaskTransferResult { claim_revision, replayed, checkpoint }`. The same `transfer_id` with the same request (task, claim
  revision, target and its run) answers the first result with `replayed` and no `checkpoint` (it went with the claim it was
  written at), even after the task moved on; with another request `task.transfer_reused`. A stale claim
  revision is `protocol.invalid_message` `field` `claim_revision`; no checkpoint at it is `task.checkpoint_missing`; an unreachable one
  `task.checkpoint_unreachable` `missing`; a look (or its fetch) that could not be made `task.checkpoint_unchecked` `reason`
  (`timeout` when its Git ran out of time, `failed` otherwise); held leases `task.leases_held` `paths`. Nothing is half moved. A writer keeps at most 16
  receipts per task, durable before its answer. On a node's own board (S5) the writer is the target's node: it looks in the
  target's checkout itself, read only, outside the board lock, then checks again under the lock that the card has not changed. The
  check in the answer's `checkpoint` is that look, and nothing moves when the look fails or the card changed. The holder's checkpoint
  goes with its claim. The move is one commit, and delivering the target's prompt follows it as a dispatch's delivery does. A prompt
  that cannot be delivered gives the task back to the board, open and with no anchor: the answer is that delivery error, or, for a
  paste that fails later, the board shows the task open. The checkpoint has gone with the holder's claim and `last_transfer` stays.
  The transfer's receipt is dropped in that same commit, so a retry is refused at the claim revision
  (`protocol.invalid_message` `field` `claim_revision`) and never replays a move the board no longer holds. A replay is answered
  before the target's run is checked, so it also answers after that run ended. The store keeps `last_transfer` and the receipts with the card through later claims; a store with any of them is
  written at version 4, and one that fails its checks when opened is dropped as a checkpoint is.
  On the shared board (S8b) the hub is the writer, and lists `task.transfer.shared.v1` to the unscoped owner's windows. It publishes
  `task.transfer.target.v1`, `task.dispatch_ref.v1` and `board.history.v1` in `NodeSnapshot.capabilities` beside `task.dispatch`, so a
  window offers as targets only agents on machines whose link negotiated all four. A node offers `task.transfer.target.v1` (step 2e)
  while its mesh reaches the hub, whatever boards it writes, and answers the probe and the hub's transfer reference below;
  `task.transfer.v1` cannot tell, as a node offers it only while it writes a board of its own. It checks the request under its lock, as above: a replay is answered at once. The
  target's machine must have agreed on `task.transfer.target.v1`, `task.dispatch`, `task.dispatch_ref.v1` and `board.history.v1`, or the answer
  is `protocol.capability_missing` naming the first it lacks. Then the hub sends that machine a `TaskCheckpointProbe` (5 s at most; its
  refusal is the answer, with the task named in a `task.checkpoint_unchecked` (the probe carries none), and a look that is not
  `REACHABLE` is `task.checkpoint_unreachable`; an older node's `NOT_REACHABLE` with no `missing`, a look it could not make, is
  `task.checkpoint_unchecked` `failed`). A node answers a probe whose look it could not make with that refusal, never a check. Then it routes a replacing `TaskDispatch`
  carrying a reference only the hub mints for this transfer: single-use, bound to the task, the claim revision, the target and its runs
  and the transfer id, and waiting two minutes. The target's claim under that reference checks everything again under the hub's lock.
  It moves the task, writes the `TRANSFERRED` line and the receipt in one store append, and its answer carries the checkpoint, which the
  target's node writes into the prompt (never saying the target shares the holder's checkout, which only that node could tell). The
  old holder's machine gets the board's fixed notice from the hub, sent from that commit, once for each move. The answer is the node's refusal, `node.timeout` (a retry replays a
  move that went through), or `TaskTransferResult` with the checkpoint carrying the probe's check. The hub keeps the receipts as a
  settings row per task (`task-transfer.<project>.<task>`), removed when archive retention purges the task. The card's last hand-on
  is read from that `TRANSFERRED` line, which comes right after the move in the hub's log. It is `by` `owner` for the owner's own move
  (whose line has an empty `text`), `from_agent_id` and `to_agent_id` the line's holder and assignee, and `claim_revision` the move's. It is kept
  through later writes, as a node board keeps it, and sent in the owner's `TaskSnapshot.last_transfer`, never to a scoped window. The
  owner's open window takes it from the line itself (t-3704). Only the hub's own line counts: a machine's line, and the hand-on a card
  had on a machine's board before that board joined the hub's, are not kept. A leader's move on the shared board (S11b) writes
  `leader:<node>/<agent>` in its line's `text` and the owner it acted for as the line's `actor_user_id`; the card's last hand-on is then
  `by` that `leader:<node>/<agent>` and `for_owner` that person, read only from the hub's own line whose `text` is exactly `leader:` and
  a hub-wide agent key and whose `actor_user_id` is set (anything else reads as the owner's). A scoped window's `TaskRead` gets a
  `TRANSFERRED` line without its `text` and `actor_user_id`, as it gets no last hand-on.
- **`TaskCheckpointProbe`** (`CommandRequest` 200), hub to the target's node, never forwarded from a client: `project_id`, `checkpoint`, `agent_id` (an agent of that
  node, whose checkout is looked in). Answered with `CommandOk.task_checkpoint_check` (92).
- **The leader's hand-on on the shared board, schema step (S11)**, the accepted
  [supplement](../reviews/2026-12-07-t3205-s11-schema-supplement.md), inert: `TeamLeaderTransfer` (`team_version` 1, `from_run_id` 2,
  `grant` 3, `task_id` 4, `replace_claim_revision` 5, `transfer_id` 6) in `TaskDispatch.leader_transfer` (9) and
  `TaskCheckpointProbe.leader_transfer` (4), under the capability `team.move_on_quota.target.v1`. The hub fills it only on its own probe
  and dispatch: a client's `TaskDispatch` carrying it is `auth.forbidden` whatever its role. `TaskDispatch.leader_give` and
  `replace_claim_revision` keep their meaning.
- **The target checks the leader's hand-on itself (S11a).** A node offers `team.move_on_quota.target.v1` while its mesh writes teams and
  its policy `team.leader_give` is not `off`, and checks that policy again at each probe and dispatch (the one it started with: an edit takes effect at its restart) (`team.grant_refused` `reason`
  `policy` when it is `off`, or `same_machine` and the grant's leader runs on another machine). Then, at the probe before it looks in the
  checkout or fetches, and again at the dispatch, it checks the hand-on as a carried give (S8), with `move_on_quota` in place of `give`:
  the grant in force in the statement it kept, at that version, with those very bytes (`team.grant_refused` `version`, or `signature`
  when no device it trusts vouches for it); unexpired by its own clock (`team.grant_expired`); `move_on_quota` held and the stamped run
  the grant's bound run, the one a leader of this machine runs now (`team.not_leader`); a target that acts without asking only if the
  grant includes such agents. A hand-on without a grant, a 16-byte run, a task, a non-zero replaced claim or a 16-byte non-zero transfer
  id is `protocol.invalid_message` `field` `leader_transfer`, and so is a dispatch that carries it beside `leader_give`, with a non-zero
  outer `replace_claim_revision`, without `dispatch_ref`, naming another task or a node's own board. A refused probe is answered with
  the refusal, never a check. A dispatch that holds counts against the leader's rates (named `node/agent`, as a carried give), then
  claims as the owner's hand-on does (S8b: the hub's reference, the replaced claim, the checkpoint in the prompt), stamped
  `leader:<leader>`; held or queued, it is dropped and the task given back when the grant ends or expires before it reaches the agent.
  A node without a carrier of gives answers `protocol.capability_missing` `team.move_on_quota.target.v1`. The hub sends neither until
  it agrees on the word (S11b).
- **The hub carries a leader's hand-on on the shared board (S11b).** The hub agrees on `team.move_on_quota.target.v1`. A leader's node
  sends `task_transfer` as a `BoardCall` stamped with the calling run (`from_run_id`); its arguments are those of the mesh tool, with
  `to` an agent of the leader's machine or `node/agent`. The hub checks, in the order of a leader's give: the board is not joining
  (`team.joining`); the grant in force names this leader on the machine the call came in on, holds `move_on_quota`, and its bound run is
  the stamped one and live in the hub's view (`team.not_leader`); it has not expired by the hub's clock (`team.grant_expired`); the target
  runs in the project and is not the leader (`mesh.recipient_unknown`, `protocol.invalid_message` `field` `to`); its machine agreed on
  `team.move_on_quota.target.v1` (`protocol.capability_missing`, and nothing is sent to it: an older node would take the probe as the
  owner's); the hub knows who set that grant (`team.grant_refused` `reason` `version` otherwise); then the rates shared with the leader's
  gives (`mesh.rate_limited`). Then it reads the board as for the owner's transfer, with the claim revision the call names or the card's
  now and the transfer id it names or a new one, and probes and dispatches as above, each carrying `TeamLeaderTransfer`; the dispatch's
  own `replace_claim_revision` is 0, and its reference is the owner's it acted for. At the target's claim the hub checks the grant
  again under its lock: the same version, the same leader, unexpired, `move_on_quota` (`team.not_leader`, `team.grant_expired`). A
  leader's receipts are kept in their own settings row (`task-transfer-leader.<project>.<task>`), under an id made from the grant's
  bound run and the leader's transfer id, each bound to the grant version it was made at: the same id under another version is
  `task.transfer_reused`. The leader's tool answer is as on a node's own board (`task_id`, `to`, `transfer_id`, `from_claim_revision`,
  `claim_revision`, `replayed`, and on a move the checkpoint it moved at, without the probe's check: the hand-on goes on only after
  the target's look found the checkpoint reachable). The hub's `TeamChanged` that sets a shared grant
  names the person whose device signed it (`actor_person_id`, the owner's window only), and the hub keeps that person with the grant
  in the stored board: the owner a leader's hand-on acts for. A grant set before has none, and a leader's hand-on under it is refused
  until the owner renews it.
- **`TaskTakeBack.local_board_node_id`** (4): the owner's Take back of a task on a node's own board, at that board's assignment
  revision; empty is the shared board, as before. It is the recovery from a holder that cannot yield, so no checkpoint is needed (S6). That
  node refuses it as it refuses a transfer (`protocol.capability_missing` with no board of its own or for the shared board,
  `board.unavailable` for another node's board, `protocol.invalid_message` `field` `project_id`), and takes it only while the card is
  claimed (`field` `task_state` when it is open, in Review or done) at that claim revision (`field` `claim_revision` when it moved on,
  is 0, or was claimed before claim revisions were kept). Then the holder's claim ends in one commit: the card is open, with no anchor
  and no checkpoint (both were the claim's), and keeps its `last_transfer` and receipts. Leases are not looked at; they end with the
  holder's run or the owner's release. A dispatch prompt for the task that has not reached the old holder yet (held while it is busy,
  or queued behind its turn) is dropped, here and after a transfer. The old holder gets a fixed notice that the owner took the task back, and its later
  `task_checkpoint`, `task_complete` and `task_release` on the task are refused. Answered with an empty success, as the shared board's
  Take back is. A retry after it went through is refused: the card is open (`task_state`) or claimed again (`claim_revision`). A node of
  0.3.57 offers `task.transfer.v1` but refuses a Take back with `protocol.capability_missing` `task.take_back`.
- **A node board's claim revision** (S6b, a schema step): `LocalTaskBoardRow.claim_revision` (11) and `TaskSnapshot.claim_revision`
  (17), the claim's revision while the card is claimed, 0 when it is open, in Review or done, or was claimed before claim revisions
  were kept (the same 0 a Take back or transfer refuses). The node fills it in every row it sends; the hub carries it into the
  window's card, inline or as the board's own row in the overflow, where the row goes (no new blanking: it is a fencing number and
  grants nothing); a hub or node of 0.3.57 leaves it 0. A window or the CLI names it in the owner's Take back and hand-on. The shared
  board's card leaves it 0 (its hand-on comes with S8).
- **The leader's `task_transfer`** (S7, a mesh tool, no new message): on a project whose tasks a node's own board writes, the leader
  the grant in force names may hand a claimed task on at its holder's checkpoint to another agent of the project on that node, while
  the grant holds `move_on_quota` (never a default action) and has not expired. The node checks the calling run is the grant's bound
  run, then the machine's `team.leader_give` policy and the leader's rates (shared with its gives), the owner's signature on the
  stored grant again, a target that acts without asking (only when the grant includes it), and that the board is writable (a
  hand-over to the hub freezes it: `team.joining`). It vouches for the target as for the owner's transfer: an agent of that project in
  its ledger, not ended, run by the supervisor now (`protocol.invalid_message` `field` `to`), with a checkout (`target`). Then the move
  is the owner's (the same writer, checks, commit and prompt), recorded with `by` `leader:<agent>`; on a node's own board the record's
  `for_owner` is empty, because the node knows the owner's signing device, not their user id. The target's prompt is the grant's: if
  the grant ends before it is typed, it is dropped and the task given back, open, and the leader gets `team.not_leader`. A first call
  names the task and the target, and may name its own `transfer_id` (32 hex) and `claim_revision`; the node picks an id when none is
  named and moves from the card's claim revision now, and the answer carries both (`transfer_id`, `from_claim_revision`). A repeat
  with the same `transfer_id` and `claim_revision` (the card's, `claim_revision` on the row since S6b) replays its first answer while
  the target runs the same run. A plain repeat after a lost answer is refused once the task has moved (`mesh.recipient_unknown` while the target
  holds it, `field` `claim_revision` once it is open again), so nothing moves twice. The shared board's leader transfer waits for the hub's grants (S11).
  A node offers `team.move_on_quota.v1` while its mesh writes teams on its own boards, beside `team.leader_give.v1` (S7b, the lead's
  call): `task.transfer.v1` cannot tell, because a node of 0.3.57 offers it without the leader's transfer. The hub publishes both
  words in the machine's capabilities (`NodeSnapshot.capabilities`), and the window offers `move_on_quota` in the leader's permission
  only where the board's writer offers both. Before S7b the hub published neither, so the window never offered the leader's
  permission on a machine's own board.
- **The target's fetch** (S4b, the machine's own policy, no new message): while the target's node has `task.checkpoint_fetch = on`
  in its policy file (off by default; any other value keeps it off and is a line not understood), a transfer whose look finds a
  commit or the branch missing in the target's checkout fetches once and looks again; the owner's and the leader's transfers alike.
  The fetch is refused when the checkout's own config (scope `local` or `worktree`, which an agent may write) sets `core.sshCommand`,
  `core.gitProxy`, `core.askPass`, `core.alternateRefsCommand`, or any `credential.*`, `url.*`, `http.*`, `protocol.*`, `fetch.*`,
  `transfer.*` or `bundle.*` key (`fetch.bundleURI` would copy in a file before connecting). A key the checkout gains after that
  check runs no program (t-3596): the fetch sets `fetch.bundleURI` and `core.alternateRefsCommand` empty with `-c`, runs ssh through
  `GIT_SSH_COMMAND` set to the person's own `core.sshCommand` (system, global or command-line scope, else `GIT_SSH`, else `ssh`),
  empties the credential helper list and adds back the system and global helpers (`GIT_CONFIG_COUNT`; a git without it does not
  fetch), and passes `--upload-pack=git-upload-pack` and an empty `--refmap`. It
  fetches from the branch's configured remote (`branch.<branch>.remote`), else the checkout's only remote (none, several, `.`, or a
  name that is not a plain remote name: no fetch), whose URL must hold a `/` (git reads a legacy `.git/remotes/<name>` or
  `.git/branches/<name>` file only for a name without one). git applies `remote.<URL>.*` keys to a fetch by that URL, so any such key,
  in any scope, refuses it. The fetch itself goes through a remote of its own, defined only in its environment with a random name
  (`agora-cpf-` and 128 bits) whose URL is that name, rewritten to the remote's URL by the fetch's own `url.<URL>.insteadOf`: no
  `remote.<URL>.*` key and no `url.<base>.insteadOf` rule of the checkout's config applies, even one written after the check, while
  the person's own rewrite rules (system, global and command-line scope) the node applies to the URL first, as git would; no
  remote-tracking branch moves; over `https` and `ssh` only (`GIT_ALLOW_PROTOCOL`, which overrides every `protocol.*` setting); with
  no tags, submodules, hooks, automatic maintenance, `FETCH_HEAD`, pruning or prompt; within its deadline (3 s, 10 s on Windows), after
  which its whole process tree is stopped. The branch goes only into `refs/agora/checkpoint/<task id in hex>/branch` (a checkpoint with no branch fetches its
  commits into `…/commit-<n>`), which counts as the branch for that look only, so the person's own refs never move; the private refs
  stay, holding the work for the target. At most 6 fetches a minute per project, failed ones included. A fetch that fails, is refused
  or is over that bound leaves the look's answer, `task.checkpoint_unreachable`, with no retry; one that ran out of time is
  `task.checkpoint_unchecked` `timeout`, since what the copy lacks is then not the reason. The hub's `TaskCheckpointProbe` stays
  read only: a hub never makes a node fetch.
- **The shared board's checkpoint** (S8a, capability `task.checkpoint.shared.v1`, the lead's call like S7b; no new message). The
  hub offers the word from this build, and a node while its mesh reaches the hub (step 2e of S8b); a node lists `task_checkpoint` on a shared project only while its hub agreed on it, and before
  that answers it `protocol.capability_missing` as before. The node forwards the call as the `BoardCall` tool `task_checkpoint`, its
  arguments as the agent wrote them (the summary redacted as other task text that leaves the node, never cut to fit), with
  `BoardCall.from_run_id` (6) naming the calling connection's run, and only while that run is the agent's run now (else
  `task.not_owner`, and the hub is not asked). The hub reads the arguments as a node's own board does, then takes the checkpoint only
  from the task's holder as it stands: a claimed task (not done) whose owner is that node's agent (`task.not_found`, `task.not_owner`),
  run by the run `from_run_id` names in the hub's view (`task.not_owner`), at most once a second per task (`mesh.rate_limited`). It
  pins it to the row's claim revision, the hub sequence of the task's last `TaskChanged`, stamps the holder, the time and
  `leases_released` (the holder keeps no live lease in the project), and keeps it as its own `TaskCheckpointChanged` (127) with a
  `CHECKPOINT` history line whose text is the summary; the answer is `{ task_id, claim_revision }`. It survives the hub's restart
  (the event store). Any later `TaskChanged` of the task moves the revision and drops it. A window limited to projects never gets it
  in a card, and its `TaskRead` shows the `CHECKPOINT` line with no text. The hub writes no `check`;
  the target's node writes it at a hand-on (S8b). `BoardCall.from_run_id`'s schema comment
  still names only `task_take_next` and the dispatched claim; it gains `task_checkpoint` in the next schema step the maintainer
  approves.
- **What never moves**: the conversation or session file, the source's history, tokens, the account or its login, the source's
  uncommitted files. The target starts in its own checkout from the refs.
- Golden fixtures: `schema/fixtures/v1/` for the new messages.

### Turn Tailscale access on or off from the window (ADR-0067 Amendment A3, t-6760)

`CommandRequest.remote_access` (230, `RemoteAccess`) and its answer `CommandOk.remote_access` (110, `RemoteAccessResult`), capability
`remote.access.v1`. The capability is named in
`agora_protocol::handshake::NAMED` and agreed on by the hub (`HUB_CAPABILITIES`) but not in the hub's published list (the list was full, 32 of 32, when it was added): it is negotiated on a node's link and
the hub reads it for its own machine's node, never a window; the window asks `GET /api/reach` (`fromWindow`) whether the button is there.

- **Who and where.** Only an unscoped owner's request, and only to the node on the machine the hub runs on; any other node (and a hub with no machine of its own, or a request naming none) is refused
  `remote.not_hub_machine` (`node_id`, what the request named; hub step, t-6760 step 3), before anything is sent. The hub cannot make the request: it holds no device key. A session alone cannot either: the
  signature is a trusted device's.
- **Signature.** ES256 (fixed 64 bytes, r then s) by `signer_device_id`, a device the node trusts (ADR-0061), over the bytes
  `agora-remote-access-v1`, one NUL, then `F(node_id) F(operation) F(port) F(expires_at_ms) F(nonce)` (`F(x)` is the decimal byte length of
  `x`, `:`, then `x`, as for `agora-node-restart-v1`): `operation` is the ASCII word `tailscale-on` or `off`; `port` and `expires_at_ms` are
  canonical decimals (`port` is `0` for `off` and, for `tailscale-on`, `0` means the default HTTPS port); `nonce` is the 16 bytes as 32
  lowercase hex characters. `node_id` is the node's own id, so a request for one machine is refused on another. Vectors:
  `schema/fixtures/signing/remote-access-v1.json`.
- **Freshness.** `expires_at_ms` is at most 5 minutes after the node's clock and not past; the `nonce` is single-use on the node until then
  (a repeat is `device.signature_invalid`; the node keeps spent nonces on disk until they expire, so a restart does not free one).
- **What the node does** (node step, t-6760 step 2): checks the request as above (`device.signature_invalid` for anything wrong with the
  signature, the time, the node id or a repeated nonce; `protocol.invalid_message` with `field` `operation` or `port` for a malformed one;
  `auth.forbidden`, `action: remote_access`, for a device the owner limited to projects), then runs the same code as `agora remote tailscale
  --serve [--port N]` or `agora remote off`, with every refusal of rung 3 kept. The node's policy `remote.from_window = on | off` (default
  `on`; any other value and an unreadable policy file mean `off`) forbids it: the node does not offer the capability and a request that
  arrives anyway is `node.policy_denied` (`rule: remote_from_window_off`), said before the signature. Without a runner (a node on a
  machine that does not run the hub) the capability is not offered. Rung 3's own refusals are machine-local codes that were never sent;
  over this command they come back as `RemoteAccessResult.refusal` (the code, e.g. `remote.password_required`,
  `remote.serve_port_in_use`, `remote.tailscale_missing`) and `refusal_param` (a port or a user name), with nothing changed, so the window
  can say why in words; `remote.failed` (no parameter) is the one word added for a failure that is none of those (a file of the hub's
  folder that could not be written), its details staying in the machine's own log.
- Golden fixtures: `schema/fixtures/remote-access/` (only added); `crates/agora-protocol/tests/remote_access.rs`.

### Restart a closed directory agent (ADR-0179)

Only an unscoped owner can send `AgentRestart` to a machine advertising `agent.restart.v1`.
Both steps use a fresh owner device signature under `directory-action-v1`, with the local agent id as path,
empty project and both flags false. Without a plan the operation is `restart_plan` and kind is `plan`.
The result is `agent_restart_plan`. With a plan the operation is `restart` and kind is the lowercase
hex SHA-256 of the UTF-8 bytes of the v3 signed list of these fields, in order:

1. Agent id, run id (lowercase hex), folder, project id, kind and account id (`none` for the ordinary login).
2. A nested signed list of alternating setting ids and values and a nested signed list of launch option ids.
3. Skip-permissions bit, recorded session id (empty when continuation is unavailable) and new-session bit.
   Each bit is the string `1` or `0`.

The machine compares the whole plan again while reserving the start. Only ended, retained user starts
in ordinary folders with a known account, run identity and supported terminal kind qualify.
A missing or held session blocks continuation. A new conversation needs its own confirmation.
Success returns `agent_launch` with the original id. The decision gives no team role.

### Selected system prompt (ADR-0182)

With `agent.prompt_launch.v1` and `AgentKind.system_prompt`, an owner may send
`AgentPromptLaunch` on a fresh start in the selected folder. The signed
`prompt_launch` request binds the launch choices and the exact signed item revision.
The node verifies the item, project, kind and local policy separately. A private edit
is scoped to this project and kind and is never published. The node stores a private
copy by revision. Only the revision enters the ledger and `AgentRestartPlan`.
Continuations verify the saved copy again and fail if it is missing or no longer
trusted. Updating the library leaves earlier conversations on their saved revision.
A tool may also retain instructions from the original conversation.
Private edits sign the publication statement prefixed with the ASCII bytes `private-prompt-v1` and a NUL. Only the launch and saved revision verifiers accept that domain.

### Reviewing a saved prompt (ADR-0182)

With `agent.prompt_review.v1`, the unscoped owner can send `AgentPromptReview` with
a signed `prompt_review` directory action, local agent id as path and `read` as kind.
Only this direct reply carries the saved text. A replacement is offered only for a
public revision with a newer signed item listed and accepted for the same name,
project and kind. A private edit is never replaced by a library refresh.

A confirmed upgrade sends the same command with both the original restart plan
and the selected replacement revision. The `prompt_upgrade` signature uses the
fresh-conversation restart digest with the replacement revision appended to its
signed list. The node rechecks the old run, plan and available revision. The agent
must already be closed. An upgrade never closes a running process or changes an
existing conversation in place.
The ledger retains up to 16 previous conversation and revision pairs per agent for Continue one, scoped to the same folder, account, project and kind.
