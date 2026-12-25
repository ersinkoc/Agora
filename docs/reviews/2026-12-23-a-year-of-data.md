# A year of hub and node data on Linux

This review uses synthetic data only. It never opens a person's hub database or
a copy of it. The source tree is `488ff6992` (the 0.3.97 release candidate;
the package version string was still 0.3.96 before the release commit). The earlier
[performance measurements](../design/performance.md#hub-cold-start-against-history-size-t-453-2026-12-09)
already found that full replay of 514,258 events takes more than the 500 ms
`Hub::open` budget. The replay checkpoint now avoids most of that work when it
is usable, but does not reduce the event log. The
[service long run](2026-12-22-service-long-run.md) measured twenty mixed
rounds and checked several node bounds. This review asks what a calendar year
adds beyond those runs.

## Method and limits

The scratch hub was initialized by `agora hub run` in a new temporary home;
its stopped SQLite database was then filled with protobuf events and a board
snapshot. The generator made one shared project on four machines, twelve
synthetic agents, 14,000 cards per year, 100 messages per day, 20 requested and
resolved approvals per day, 96 usage readings per day, and four devices. All
but the newest 100 cards were completed. The board kept at most 1,000 active
and 5,000 archived cards. A valid audit chain accompanied the approvals;
`agora hub audit verify` passed on the scratch database. Three independently
seeded homes represented days 30, 182 and 365. The hub was started from each
without a replay checkpoint, the web page was opened in Chromium at 1440 × 900,
and the CLI made a SQLite backup. All timings below are single runs, not
percentiles. The first page time is from reload until the home overview names
the twelve agents; the board time includes opening Projects and the project
and ends when the lanes appear. The first board page shows 100 cards.
The scratch `agora` program was a **debug** build from a private Cargo target;
its cold-start, page and backup timings do not estimate release performance.
Database sizes and event counts do not depend on that build profile.

This first mix is a **lower bound** for active use: it has no continual agent
resource reports. A ten minute fake-agent run and a scaled rerun below account
for those. The generated agents have no real accounts, terminal output, or
source repositories. Neither these timings nor a direct SQLite seed represent
the performance of a hub receiving events over the network while people edit.

| Age | Created / kept cards | Events after sign-in | Audit rows after sign-in | `hub.db` | Cold hub start | Home reloads | Board | Backup time / file |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 30 days | 1,150 / 1,150 | 9,474 | 607 | 1.93 MB | 315 ms | 166, 128, 144 ms | 445 ms | 50 ms / 1.90 MB |
| 182 days | 6,980 / 6,000 | 63,816 | 3,647 | 10.94 MB | 604 ms | 220, 125, 136 ms | 419 ms | 110 ms / 10.80 MB |
| 365 days | 14,000 / 6,000 | 135,084 | 7,307 | 21.14 MB | 1,057 ms | 235, 138, 207 ms | 417 ms | 159 ms / 20.84 MB |

The year file uses 15.46 MB in the `events` table, 2.95 MB in its unique
index, 1.38 MB in `settings` (mostly the 1.37 MB board snapshot), 0.74 MB in
`audit`, and 0.39 MB in `audit_chain`, from SQLite `dbstat`. The measured WAL
after the backup was 0.16–0.19 MB and must be counted separately while the hub
is running. A backup excludes the replay checkpoint files and the service log.

## The events a working agent adds

| Kind | Written when | Storage |
| --- | --- | --- |
| `AgentStateChanged` (31) | A reported or detected state changes; repeated status does not represent a new transition. | Durable event. |
| `AgentActivity` | A tool or step line changes. The node sends an `AGENT_ACTIVITY` frame to the hub and window. | Memory only; no `events` row. |
| `AgentUsageReported` (33) | The adapter, hook, or usage-file reader reports a new usage reading. | Durable event; rate depends on agent kind and its reporting. |
| `AgentResources` (146) | The node samples every 10 s and sends if CPU changes by at least five points, memory by a quarter, or 60 s has elapsed since its last report. | Durable event even for a steady working process. |
| `NodeResources` (12) | The node reads machine load every 30 s and writes when a figure crosses its threshold, at most once per minute; a change in running agent count can also cause a write. | Durable event per machine. |
| `TaskChanged` (61), task fields/history, `MessagePosted` (60), approvals (50/51), reach/unread (137/124), `NodeLink` (14) | A card operation, message, decision, reach/count change or link edge occurs. Presence and activity lines themselves are not periodic durable events. | Durable events with workload-dependent rates. |

The protocol arms are in `schema/agora/v1/events.proto`; node producers are
`daemon/events.rs`, `daemon/node.rs` and `agent_resources.rs`. The hub's
`activity.rs` and `agora-protocol/src/frame.rs` explicitly keep activity lines
off the event store. The ten minute fake-agent count below separates the
periodic durable kinds from this first board-heavy fixture.

A separate scratch node, hub and one `agora-fake-agent --script` process ran
for 602 seconds. The fake process wrote a new terminal work line once a minute
and stayed alive throughout. This count-only run used the local 0.3.96 binary
while another Cargo suite ran on the machine; it is **not** a timing sample.
The scratch hub ended with 10 `AgentResources` rows totaling 480 payload bytes:
**60 rows and 2,880 payload bytes per working agent-hour**. There was one
`AgentStateChanged` at start and one `AgentExited` when the fake process ended,
and no durable `AgentActivity`,
`AgentUsageReported`, `TaskChanged` or `MessagePosted` from this fake kind.
The machine produced 12 `NodeResources` rows totaling 1,164 payload bytes;
its load moved during the concurrent Cargo run, so that rate is not a quiet
machine estimate. The node's data folder held about 4 KiB of ordinary files;
it created one listener lock. The sample's hub database was 262,144 bytes.

At just the measured agent-resource rate, twelve agents working ten hours a
day for 365 days add **2,628,000 durable events** and **126,144,000 payload
bytes** (120.3 MiB), before SQLite row/index pages, machine reports, tasks,
usage, approvals or audit. The scaled scratch sweep below writes valid protobuf
events with distinct producer sequences; a payload sum alone is not a disk
estimate.

| Age with agent resources | Event rows | `hub.db` before open | `events` table | Event unique index | Board snapshot in `settings` |
| --- | ---: | ---: | ---: | ---: | ---: |
| 30 days | 225,466 | 26.89 MB | 20.71 MB | 5.59 MB | 0.25 MB |
| 182 days | 1,374,208 | 163.91 MB | 126.93 MB | 34.82 MB | 1.37 MB |
| 365 days | 2,763,076 | 328.13 MB | 256.67 MB | 68.73 MB | 1.38 MB |

| Age with agent resources | Cold hub start | Home reloads | Board page | Backup time / file |
| --- | ---: | ---: | ---: | ---: |
| 30 days | 1,118 ms | 236, 126, 195 ms | 397 ms | 228 ms / 26.35 MB |
| 182 days | 5,442 ms | 252, 165, 172 ms | 430 ms | 1,019 ms / 160.60 MB |
| 365 days | 10,822 ms | 183, 141, 162 ms | 431 ms | 1,861 ms / 322.87 MB |

Cold means no usable replay checkpoint: the fixture was filled while the hub
was stopped. It is the fallback after a missing, invalid or incompatible
checkpoint. The debug build crosses the project lead's 3 s operational
threshold by six months. A release timing for this exact year fixture was not
taken; the larger release-profile replay measured below bounds a related mix. The first page
and board page stay roughly flat in this model;
the browser asks the hub for a current projection rather than replaying all
events itself. The backup grows with the whole SQLite file, even though its
current view is small. A warm checkpoint measurement follows below.

The year file adds 307.1 MB over the earlier board-heavy mix, or about **7.0
KB of SQLite file space per working agent-hour** across the 43,800 agent-hours
modeled. The event table and its unique index account for nearly all of this
delta. This is a minimum steady resource rate, not a forecast of every agent
kind: CPU or memory changes can cause up to one `AgentResources` event per 10 s
(six times the steady rate), and usage reports, messages and task operations
are separate. The 10-minute machine-load sample was intentionally not
multiplied into this table because concurrent Cargo work changed its rate.

Each scaled hub then ran for at least 30 seconds so the checkpoint watcher
could write a replay checkpoint, and was stopped and reopened without changing
the event log. One checkpoint sidecar was present in each home: 139,186 bytes
at 30 days, 543,100 at 182 days and 557,091 at 365 days. The source checks
every 30 seconds and attempts a checkpoint after 50,000 new events or an hour
with new events, with a five-minute minimum gap between attempts
(`replay_watch.rs:22-30`). A clean stop attempts to cover a tail of at most
100,000 events. The checkpoint is a current projection, so its file size is
driven by retained state rather than every past resource reading.

| Age with checkpoint | Warm hub start | Home reloads | Board page | Backup time / file |
| --- | ---: | ---: | ---: | ---: |
| 30 days | 266 ms | 233, 188, 143 ms | 460 ms | 228 ms / 26.35 MB |
| 182 days | 254 ms | 178, 135, 148 ms | 419 ms | 985 ms / 160.60 MB |
| 365 days | 254 ms | 189, 159, 169 ms | 442 ms | 1,878 ms / 322.87 MB |

The 10.8 s full replay is therefore a fallback, not the normal restart for a
hub with a valid checkpoint. The checkpoint's compatibility key is
`CARGO_PKG_VERSION` (`replay_checkpoint.rs:35`): the first start after a
version-string change ignores older sidecars and replays all events, until a
new checkpoint is written. A database restore without its sidecars, corrupted
or incomplete sidecars, and a log whose anchor events differ also trigger
full replay when neither of the two slots is valid. An ordinary crash does not
by itself invalidate an intact earlier checkpoint; it may leave a tail to
replay. A crash before any checkpoint exists, including soon after an update,
does leave the next start cold. These are conditions from the source, not a
measured frequency of actual updates or crashes.

`AgentResources` is read by the hub projection as the **latest** reading for
the running agent on its own machine (`projection.rs:2859`). The current
reading is copied into the agent snapshot sent to a window
(`server/client.rs:800`), so the machine and agent views can show CPU, memory
and process counts. It is cleared on stop and remains as last-known data while
the machine is offline (`projection.rs:466`). An older individual reading is
not queried for a trend chart in this code; it remains in `events` for replay,
older subscribers and backup/restore. `store.rs` has no normal event pruning,
and [hub replication](../design/hub-replication.md) explicitly says the event
log is not trimmed today. The replay checkpoint speeds reconstruction but does
not thin those rows.

## What persists

"Bounded" below means a product rule caps rows, bytes or age as stated. A
per-object cap without a cap on the number of objects is **not** a total size
bound. "None" means the normal path has no count, byte or age retention rule;
manual removal, restore, or deleting a user or device is a different action.

| Hub store | Bound and read cost | Source |
| --- | --- | --- |
| `hub.db: events` and its producer/sequence index | **None**. Every accepted durable event is appended. The replay checkpoint limits startup reads when valid, but the history and index keep growing. | `store.rs`, `hub/replay_checkpoint.rs` |
| `hub.db: audit`, `audit_chain` | **None**. Approval and security activity is linked to a tamper-evident chain; normal deletion is barred. Verification and backup read it all. | `audit.rs`, `audit_chain.rs` |
| `hub.db: settings` | One value per key, but key count is not capped. Each shared board snapshot keeps at most 1,000 active and 5,000 archived cards; many projects can still grow the total. | `store.rs`, `agora-mesh/src/broker/fields.rs` |
| `hub.db: producers`, `devices`, `users`, `passkeys`, `grants`, `user_devices`, `clipboard_identities`, `clipboard_members`, `plugins`, `plugin_grants`, `user_settings`, `user_settings_tags`, `task_review_projects` | Current named entities and relationships; no total count or age cap. They shrink when their owner removes one. | `store.rs`, `users.rs`, `devices.rs`, `plugins.rs` |
| `hub.db: enrollment_codes`, `signin_codes`, `sessions`, `device_endorsements`, `device_revocations` | Expiry or consumption pruning; bounded by arrival rate during their validity, not a fixed row count. | `enroll.rs`, `signin.rs`, `devices.rs` |
| `hub.db: resyncs`, `shared_item_refusals` | Resync history has **no** age/count pruning. Refusals are current per shared-item name and cleared when that item changes, capped at 256 per item; at most 64 items can be live. | `store.rs`, `shares.rs` |
| `hub.db: metrics_tokens`, `theme_catalog`, `plugin_catalog`, `plugin_catalog_screenshot`, `shared_items` | Metrics token names have no global count or age pruning; expired/revoked rows remain visible until replaced by name. Catalogs have bounded entries and bytes; shared items cap 64 live names plus 256 removal tombstones. | `metrics_token.rs`, `theme_catalog.rs`, `plugin_catalog.rs`, `shares.rs` |
| `hub.db-wal`, `hub.db-shm` | Checkpoints normally reclaim WAL pages, but a long reader can pin them; no hard live byte cap. Shared memory is SQLite's transient index. | `store.rs`, performance design |
| `hub.db.replay.0/.1` | At most two complete projection checkpoints, not a fixed byte bound; each scales with current retained state. | `hub/replay_checkpoint.rs` |
| `hub.log` and its `.1` | One backup rotates above 5 MiB **at startup**; an uninterrupted process has no live byte cap. | `frontdoor.rs` |
| CA/key/certificate, token, listen/lock/lease marker files | Fixed number per hub; key and token contents are small and rewritten. | hub startup and identity code |

The table inventory is from `store.rs` schema plus `audit_chain.rs`. Tables
with zero rows in this fixture still consume a schema/index page in SQLite.
Browser preferences, remembered choices and the sign-in token use the
browser's `localStorage`; dismissed notices keep at most 500 ids. The private
clipboard's `agora-private-clipboard` IndexedDB has `keys` (one entry per
device id) and `pins` (one per device/peer pair); no age or total count rule
was found for those stores. The browser manages its own fetched asset cache.
These are client-side data, outside the hub backup; they were not filled by
the year fixture. Source: `apps/web/src/net/dismissed.ts`, `session.ts` and
`clipboardDevice.ts`.

| Node store | Bound and read cost | Source |
| --- | --- | --- |
| `data/events/events.log`, `ack` | The outgoing buffer is capped at 64 MiB and acknowledged events are compacted. `events.refused.*` and unreadable files moved aside for support are **never** deleted automatically, so repeated refusals have no total bound. | `event_buffer.rs` |
| `data/sessions/ledger.json` | At most 512 entries or 14 days after end; file read cap 4 MiB. Running entries remain. | `ledger.rs` |
| `data/transcripts/*.jsonl`, `*.earlier.jsonl` | Default 32 MiB per agent; two files for rotation, 30 days after end, and 2 GiB per node with older closed histories removed first. Active agents can consume their per-agent cap. | `transcript.rs` |
| `data/inboxes/<run>` and read marks | At most 8 MiB per running agent, rewritten from its bounded ring; removed on end and stale runs swept at startup. Total follows live run count. | `inbox_store.rs` |
| `data/local-task-boards.json`, `data/local-task-board-history.json`, `data/local-task-board-pauses.json` | 4,096 cards and 16 MiB for the current board file; 4 MiB and 4,096 lines for history; one line of about 100 bytes for each flow paused over a refused check, read cap 1 MiB. A too-large person-made card can make the board unreadable before the count cap. | `mesh_server/local_board.rs`, its `history.rs` and `pauses.rs`, `doctor.rs` |
| `data/jobs/queue.json`, job logs, held targets | Queue at most 256 records; ended logs age out after 24 h, with 1 GiB total; running logs and targets are exempt until end. | `jobs/store.rs`, `jobs/runner.rs` |
| `data/mesh-notices.log`, `data/attachments.log`, `data/session-switches.log`, `data/shared-items/launch.log` | Each has one `.1` rotation at its own byte threshold (1 MiB, 1 MiB, 1 MiB, 256 KiB respectively). | `mesh_notice.rs`, `attachments.rs`, `moved_sessions.rs`, `shared_items.rs` |
| `data/device-trust.log`, `data/remote-access.log`, `data/accounts/audit.log`, `data/workspaces/workspaces.log` | **None** found: append-only audit lines without rotation or age sweep. | `device_trust.rs`, `remote_access.rs`, `accounts.rs`, `workspaces.rs` |
| `data/workspaces/*.json`, `*.claim` | The registry reads at most 4,096 records, each at most 64 KiB; this is a read cap, not a byte or file cleanup cap. A claim becomes stale after one hour. | `workspaces.rs` |
| `data/agent-version-history.json`, login identities, trust/policy files, update state and staging | Fixed per-kind or per-device current records; version history caps 128 kinds and 256 KiB. Update staging removes the previous stage before a new one; one previous binary may remain for rollback. | `agent_versions.rs`, `login_identity.rs`, `device_trust.rs`, `updates.rs` |
| `m/` listener names/locks and per-session MCP configuration, `r/` relay sockets, `run/` holder notes | Socket and note bytes are small. Closed listener locks and per-session MCP files remained in the twenty-round test: no age or count sweep was demonstrated for those names. | `mesh_server`, `holder_note.rs`, service long run |
| `logs/node.log`, `.1` | Same 5 MiB **startup-only** rotation as hub. No live byte cap. | `frontdoor.rs` |
| Account homes, source workspaces, agent-native session files and package caches | User/tool owned data; Agora cannot give them a global size or age limit. Its own manifest/cache records have per-file read bounds. | `accounts.rs`, `workspaces.rs`, `session_files.rs`, `shared_items.rs` |

The node's named files above are application-owned files and the unbounded
directories it can populate; external Git, package manager, browser profile,
and agent-native logs are listed separately to avoid counting them as Agora's
retention promises. The 2 GiB transcript cap is a cleanup target after a sweep,
not an atomic write quota for every simultaneous active run.

For the node start probe, a scratch enrolled node's data folder was copied
after it had started one fake agent; the copied ledger was cleared, the old
event buffer and inbox removed, and the live Unix sockets omitted. The node
then had 360, 2,184 or 4,380 closed listener lock files: twelve agents each
starting once per day for 30, 182 or 365 days. The source project and user home
were also scratch. This is a separate stress axis from the 14,000 shared board
cards. These zero-byte locks use directory entries and inodes, not much file
content; the source's earlier twenty-round run independently found that such
closed locks remain. The timing probe waits for a successful connection to
the node's local control socket. It does not pretend that old fake chat
transcripts are a year of real agent conversation.

| Age | Closed listener locks before → after start | Node-home regular files after start | `du` allocated | Node start to control socket |
| --- | ---: | ---: | ---: | ---: |
| 30 days | 360 → 360 | 391 | 188 KiB | 712 ms |
| 182 days | 2,184 → 2,184 | 2,215 | 264 KiB | 738 ms |
| 365 days | 4,380 → 4,380 | 4,411 | 344 KiB | 764 ms |

The lock count grows without a cleanup rule, but this run did not show a
material node-start slowdown or the 3 s threshold. The node was offline from
its old scratch hub for these starts; node autonomy still held. The count is
one run per age on an idle gmktec, so a 52 ms spread is not a robust latency
regression estimate. These lock files are tiny individually; inode pressure
over more years is the concern. `du` excludes inode metadata.

Each `m/agent-*.sock.lock` is the lock inode used by the Unix listener's
`flock`, not the socket or a transcript. `agora-platform/src/unix.rs:440-464`
deliberately leaves it after close: removing a listener's lock while another
starter may be waiting lets two processes lock different inodes for the same
socket name. The node's `agent_socket::forget` removes a lock with an owned
per-agent socket folder; the flat `m/agent-*.sock.lock` path is not in such a
folder. `agent_socket::sweep` examines folders only. A future cleanup must
prove exclusive ownership, for example under the node's `data.lock`, and keep
that ownership through the sweep. Per-listener unlink is unsafe. The startup
log in `daemon/node.rs:1540` separately reports time spent taking up kept
agents; this fixture had zero kept agents. The 52 ms difference between the
360- and 4,380-lock runs is an upper bound on this test's lock-count effect,
not an attribution of all 712-764 ms. The remainder is node process and
service startup in this measurement; no narrower causal split was recorded.

## Backup size probe

The year model's 322.87 MB backup took 1.86 s. To locate the lead's 30 s
operational threshold without pretending that one project makes gigabytes of
messages each year, a **separate** copy of the scratch year database was
filled with inert 1 MiB `settings` values. Those keys are not a real workload
and do not change any person's data. The same binary made each backup after a
warm startup. With `hub.db` at 4,360,052,736 bytes (4.06 GiB), the backup
took 10.98 s and wrote 4,354,772,992 bytes. With `hub.db` at 10,811,101,184
bytes (10.07 GiB), it took **33.22 s** and wrote 10,805,809,152 bytes. The
30 s crossing is bracketed between these sizes on this gmktec and storage
state; two samples do not locate an exact threshold. Backup copies the full
database even when the current window needs only a small projection.

## Findings

The rows below record a measured miss of an operational bound or a missing
total bound found by reading the source. An absent bound is a growth risk,
not evidence that a person has already had an outage. The only observed time
threshold misses are the release-profile cold replay at eight million resource
events and the separate large backup probe. The one-year replay table above is
debug-only; it does not prove a release miss at one year.

| ID | Surface | Red proof and practical limit |
| --- | --- | --- |
| F519220 | Hub event log/index | 2,763,076 rows and 325.40 MB of event table plus index at one modeled year; `store.rs` has no normal row/age thinning. |
| F519221 | Cold replay | A release-profile hub with 8,000,012 resource-heavy events and no checkpoint took 5.59/5.65 s with cached DB pages and 6.764 s after verified page-cache eviction, above the 3 s operational threshold. A normal start with the year fixture's usable checkpoint took 254 ms. A release timing of the 2.76-million-event year mix was not taken. |
| F519222 | Full backup | 10.81 GB separate size probe took 33.22 s, above 30 s; the year workload's 323 MB backup took 1.86 s. |
| F519223 | Audit and audit chain | 7,307 audit rows after a year in the base mix; `audit.rs` and `audit_chain.rs` have no normal retention rule. This chain protects decisions and should not be thinned casually. |
| F519224 | Shared board `settings` | The single board is capped at 1,000 active plus 5,000 archived cards, but `store.rs` has no cap on the number of project setting keys. The year board's current snapshot was 1.38 MB. |
| F519225 | Hub resync records | `store.rs` retains resync history without a row or age cap; the fixture did not create resyncs, so this is a source bound finding. |
| F519226 | Hub named entities | Users, devices, producers, grants and plugins have per-object ownership/removal but no combined row limit in `store.rs`; four devices alone cannot test a high cardinality limit. |
| F519227 | Hub WAL while a reader is pinned | `checkpoint.rs` checks WAL on its schedule, but a long reader can pin pages; no hard live byte cap is enforced. The short year run left 0.16-0.19 MB, not a long-reader proof. |
| F519228 | Replay checkpoint files | Two slots cap file count, not bytes; `replay_checkpoint.rs` serializes the whole current projection. The year fixture wrote a 557,091-byte slot. |
| F519229 | Hub service log | `frontdoor.rs` rotates one 5 MiB predecessor at startup only; a process left running can exceed that before restart. |
| F519230 | Node flat listener locks | 4,380 closed `m/*.sock.lock` names remained after startup; `agent_socket::sweep` examines folders, while `unix.rs` deliberately retains the lock inode. |
| F519231 | Refused outgoing event buffers | `event_buffer.rs` caps the active buffer at 64 MiB but moves refused/unreadable files aside without an automatic total count/age cap. |
| F519232 | Node device trust audit | `device_trust.rs` appends audit lines without a rotation or age cap; no year fixture events for this operation. |
| F519233 | Node remote access audit | `remote_access.rs` appends audit lines without a rotation or age cap; no year fixture events for this operation. |
| F519234 | Node account audit | `accounts.rs` appends audit lines without a rotation or age cap; no year fixture events for this operation. |
| F519235 | Node workspace registry log | `workspaces.rs` appends audit lines without a rotation or age cap; the registry's 4,096-record read cap does not bound this log. |
| F519236 | Node service log | `frontdoor.rs` gives it the same startup-only 5 MiB rotation; the ten-minute run was too short to test a long-lived log. |
| F519237 | Browser clipboard pins | `clipboardDevice.ts` has one IndexedDB pin per device/peer pair and no age or total count sweep. The synthetic window did not fill this person's browser store. |
| F519238 | Browser clipboard keys | `clipboardDevice.ts` has one IndexedDB key per device id and no global age/count sweep; these are person/device-owned and outside hub backup. |
| F519239 | Metrics token rows | `metrics_token.rs` replaces a row only when the same name is reused; create has no total token count cap, and expired or revoked names remain listed. The year fixture did not create metrics tokens. |

The next decision belongs to the maintainer. The event log is the largest
measured growth source, but it supports replay, subscriber cursors and backup;
the audit chain preserves accountability. This review proposes **measuring a
retention or compaction design in an ADR before changing either**, including
what old readers and restored nodes would see. It does not propose deleting
any person's row or record now. The flat listener locks remain by design;
this review proposes no cleanup. No checkpoint, backup or node
start threshold should be inferred for other hardware from these single runs.

## The first restart after an update

The checkpoint header includes `CARGO_PKG_VERSION`, so a new release with a
changed version string replays the whole log on its first start even when an
intact checkpoint from the prior release is beside the database. The fallback
is correct but becomes an ordinary update cost as history grows. The update
waits that meet it are different:

| Waiting place | Current bound and consequence during cold replay |
| --- | --- |
| `agora update` CLI | Its 20 s `VERSION_WAIT` runs the downloaded program's `--version` only; the command installs bytes and returns. It does not wait for the hub to replay (`update.rs:594-638,1040-1138`). |
| Hub update supervisor | It waits 60 s for `run/hub.version` from its new child. If absent, it kills the child and restores the previous executable (`supervise.rs:102,442-472`). The file is written only after the hub has a listener (`hubcli.rs:820`). |
| `agora` front door | It waits 20 s for a connection to the started hub, then prints `frontdoor-not-ready` and returns failure. The detached supervisor and hub continue (`frontdoor.rs:32,1378-1478`). With a web or desktop choice, `up` returns before opening a window. |
| Window already open in a browser or desktop app | Its WebSocket retries after 0.5-1.5 s during the first five minutes away; one dial that fails to open within 8 s is abandoned, not the whole session (`apps/web/src/net/live.ts:128-145,451-453`). It shows connecting while the hub is away. |
| Desktop app opened while the hub is away | The saved hub gets one TLS connection check; failure shows the connect form and `unreachable`, with a Connect action. The connect form does not retry by itself (`apps/desktop/ui/shell.js:265-285`, `agora-desktop-tunnel/src/lib.rs:572-585`). |
| Nodes | They keep agents running and buffer events. The link retries after 0.5-1.5 s for the first five minutes away, then with a 30 s cap; no 30 s give-up (`agora-node/src/uplink_client.rs:184-245`). |

An exploratory debug-build replay was about six times slower and made the
front door report failure before the hub answered. That result cannot size a
release build or justify a progress-file change. The release-profile check used
base `488ff6992` plus the backup-retention-only edit in `hubcli.rs`, with the
repository's thin-LTO `release` profile, no competing Cargo run and no replay
checkpoint. No replay source changed between the two builds. Twelve synthetic
agents were started before valid `AgentResources` reports for them were added.

| Release-profile scratch run | Result |
| --- | ---: |
| 1,000,012 events, first hub listen | 870 ms |
| 1,000,012 events, separate phase passes | 815 / 789 ms total |
| SQLite `events_after` and row collection | 314 / 305 ms |
| Protobuf decode | 272 / 262 ms |
| `View::apply_at` | 194 / 189 ms |
| 8,000,012 events, first hub listen with cached DB pages | 5,653 / 5,591 ms |
| 8,000,012 events, first hub listen after page-cache eviction | 6,764 ms |

The eight-million-event `hub.db` was 1,045,700,608 bytes. For the last run it
was copied to a fresh scratch folder, fsynced and given
`POSIX_FADV_DONTNEED`. Linux `mincore` saw **0 of 255,298 database pages** in
the file cache before the hub started and 255,284 after it stopped. That is
one verified cold-cache run on this storage, not a latency percentile. The
phase tool times reading, decoding and applying separately; its loop omits
some replay checks and hub setup, so its parts approximate rather than
partition the full startup time. Its release result says skipping only the
projection update for superseded resource readings could save at most about
0.19 s per million of this event mix. Avoiding decoding or copying their
payloads might save more, but must preserve positions, forgery checks and
observers' history.

On this machine and mix, even the cold-cache eight-million-event run is below
both the 20 s front-door wait and the 60 s supervisor limit. Straight-line
scaling from the two eight-million-event starts puts 60 s at roughly 71-86
million events, or 27-33 years at the measured 2.628 million resource reports
per year. This is **only a same-build, same-storage extrapolation**: other
events, a larger projection, changed validation, load or slower storage can
change the slope. The measured result does not call for a longer wait now.

| Possible later response | Cost or condition before choosing it |
| --- | --- |
| Reuse checkpoints across releases | The format and checksum protect bytes, not a changed projection rule. A prior-release checkpoint fixture must equal full replay under new code. A broad source-hash guard would turn cold in nine of the last ten tagged release intervals; a narrower one needs a justified semantic boundary. |
| Extend the supervisor's 60 s wait only when no standby can take over | A stale local record cannot prove that no standby holds a newer owner-signed takeover record. Without reliable negative proof the 60 s cap stays. |
| Tell standbys that the primary is replaying | Needs an authenticated cross-machine path and a protocol/schema decision; a local marker cannot safely postpone ADR-0086's 90 s takeover. |
| Make full replay faster | Profiling points first to SQLite row collection and protobuf decode, not only projection updates. Any skip of superseded readings must keep log positions and validation semantics. |

The targeted `an_update_that_does_not_start_is_put_back` test passed (1/0)
using a shortened wait and a live child; it proves the rollback branch, not a
60 s production update. The 60 s rule stays below ADR-0086's 90 s standby
takeover threshold (`supervise.rs:1635-1640`), and this review changes neither.
No progress file, checkpoint compatibility rule, supervisor extension or new
ADR is needed from these measurements. **Look again when a cold start takes
over 15 s in release.**
