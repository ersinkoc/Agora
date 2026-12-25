# One schema step for the decisions of 25 December

blackview/agent-317, 2026-12-25, for agent-305. The maintainer said yes to rows 9 to 20 of the decisions page and to ADR-0212's extra
question, and later that day to one more row, why an SSH machine is offline (all relayed by agent-305). This is the table of the one
`.proto` step they need. agent-305 read it and decided the open points; the step is built as it stands here, and nothing states a
capability yet.

Written on main 4c461e38a, which has the whole ADR-0210 schema step (6179a60d0). The pause work that waits for the next round changes no
schema (agent-305).

Everything is additive. "Old" below means a version from before this step.

## Numbers

| Place | Highest in use | Held for others | This step takes |
| --- | --- | --- | --- |
| `CommandRequest` | 243 | 239 (ADR-0206, Proposed) | 244 |
| `CommandOk` | 118 | 115 (ADR-0206) | 119 |
| `Event` | 149 | none | 150, 151, 152 |
| `NodeOnline` | 16 | none | 17, 18 |
| `NodeSnapshot` | 38 | 37 (ADR-0083 Amendment B, used here) | 37, 39, 40, 41 |
| `AgentSnapshot` | 77 | 74 (ADR-0190 Amendment E, used here) | 74, 78, 79, 80 |
| `AgentStarted` | 43 | none | 44 |
| `AgentInterrupted` | 14 | none | 15 |
| `AgentUnreadChanged` | 6 | none | 7, 8 |
| `JobChanged` | 14 | none | 15, 16, 17 |
| `TaskFlowRun` | 7 | none | 8, 9 |
| Replication frame kinds | 16 | 17 is `EVENT_REFUSED` | 18 |

## Fields

| Row | Field | Writes | Reads | Old version |
| --- | --- | --- | --- | --- |
| 9, t-14604 | `AgentUnreadChanged.box = 8`, `AgentSnapshot.unread_box = 78`: enum `UnreadBox` { 0 unspecified, 1 `HOLDS_TEXT`, 2 `TOO_NARROW` }. Capability `mesh.unread_box.v1` | node | hub, window | says the count and today's reason |
| 10, ADR-0202 part 3 | `AgentStarted.kept = 44`, `AgentInterrupted.kept = 15`, `AgentSnapshot.kept = 79`: enum `KeptThroughRestart` { 0 not known, 1 `YES`, 2 `NO` } | node; the hub fills the snapshot | window | "not known": today's sentence |
| 11, t-13484 | none. `UserSettingsGet.key` gets one more known key, `read_marks` | window | the same person's other windows | an old hub refuses the key (`protocol.invalid_message`, `field: key`): each window keeps its own marks |
| 12, t-13310 | `JobChanged.reason = 15` (string, the words of `job_status`), `optional uint64 memory_cap_bytes = 16` (absent: none, or not known) | node | hub, window | "Did not finish", as now |
| 12, t-12005 | `Event.job_resources = 151`: `JobResources` { `bytes job_id = 1; string agent_id = 2; uint32 cpu_permille = 3; uint64 memory_bytes = 4; uint64 memory_peak_bytes = 5; uint64 at_ms = 6;` }. `JobChanged.resources = 17`, filled by the hub in a snapshot only. Capability `job.resources.v1` | node, on the pace of `AgentResources` (when it moves, at most every 10 s) | hub, window | no event is sent; no figures |
| 13, ADR-0190 E | `AgentUnreadChanged.wake_turn = 7`, `AgentSnapshot.unread_wake_turn = 74`: enum `UnreadWakeTurn` { 0 unspecified, 1 `STARTED` }. Capability `mesh.wake_turn.v1` | node | hub, window, the sender's machine | nothing is said |
| 14, t-13685 | `Event.standby_ready_changed = 150`: `StandbyReadyChanged` { `StandbyReady state = 1` (0 not known, 1 `YES`, 2 `NO`); `string reason = 2; uint64 checked_at_ms = 3;` }. `NodeSnapshot.standby_ready = 40`, the same message. Capability `hub.standby_ready.v1` | the standby machine's node | hub; the owner's full window only | the window goes on telling the person to run `agora status` there |
| 15, t-14036 and the disk row | none. Two error codes: `mesh.inbox_full` (`to`) and `board.not_saved` (`project_id`) | the machine that refuses | the agent that asked | an old reader keeps an unknown code as its text |
| 16, t-10728 | `NodeOnline.confinement_offline = 18`, `NodeSnapshot.confinement_offline = 39`: a word, `full`, `no_ip` or `none` | node | window | today's label |
| owed since 22 Dec, ADR-0083 B | `NodeOnline.confinement_sockets = 17`, `NodeSnapshot.confinement_sockets = 37`: a word, `full`, `abstract_only` or `none` | node | window | today's label |
| 17, t-11594 | `repeated BrowserSeen browsers = 80` in `AgentSnapshot`, at most 4. Capability of the hub `browser.seen.kept.v1` | hub | window; the node drops its five-minute renewals only where the hub states the capability | an old hub gets the renewals as now |
| 18, ADR-0067 B | `CommandRequest.remote_proxy = 244`, `CommandOk.remote_proxy = 119`: `RemoteProxy` { `RemoteProxyOp operation = 1` (0 unspecified, 1 `ON`, 2 `OFF`); `string header = 2; string host = 3; uint64 expires_at_ms = 4; bytes nonce = 5; string signer_device_id = 6; bytes signature = 7;` }, `RemoteProxyResult` { `RemoteProxyOp operation = 1; string refusal = 2; string refusal_param = 3;` }. Capability `remote.proxy.v1`. Signed as `agora-remote-proxy-v1`, with vectors | the owner's window; the node answers | node of the hub's machine | the window shows the command to type and sends nothing |
| 19, t-3558 | frame kind `REPLICA_MEMBERS = 18`: `ReplicaMembers` { `repeated ReplicaMember members = 1;` }, `ReplicaMember` { `string node_id = 1; repeated string addresses = 2;` } (IP text, no port). Capability `hub.replica.members.v1` | hub, to a standby: at the start and on a change | standby; kept with its copy | asks the local network only, as now |
| 20, t-13522 | `TaskFlowRun.note = 8`, `TaskFlowRun.check_output = 9` | the board's writer | window | `last_note` stays as it is |
| 20, t-11594, t-12073 | two comments: `BrowserSeen.allow_origins` (View is for `*` only) and `AgentSnapshot.model` (ADR-0123 Amendment A's order) | | | |
| ADR-0032, why an SSH machine is offline | `Event.ssh_tunnel_changed = 152`: `SshTunnelChanged` { `string node_id = 1; string reason = 2; uint32 port = 3; uint64 retry_at_ms = 4;` }. `NodeSnapshot.ssh_tunnel = 41`, the same message. Sent only for a tunnel whose name is the machine's id: for any other name nothing is said and the machine is shown offline, as today. No capability | hub, never a node | the owner's full window only | "offline", without a reason |
| ADR-0212's question | none (see 5 below) | | | |
| ADR-0210 | a comment: `AgentSnapshot.paused_at_ms` is the machine's clock, as `state_since_ms`, not the hub's | | | |

## Where this departs from what was written before

1. **Row 9 is a new field, not two values of `UnreadWakeReason`.** The decisions page said two values. The window's short words end in a
   default: `agent-unread-reason-word` shows any number it does not know as value 5, "Wake off". A window that was open before
   the update would say something false until it is loaded again. ADR-0190 Amendment E chose a new field for the same reason.
2. **Row 11 needs no message.** The hub already keeps values for each person (ADR-0113) and never reads them. The comment in
   `settings.proto` lists the known keys, so it gets one more. The value is at most 256 KiB: the build bounds how many marks it keeps.
3. **Row 16 is two words.** What the sockets rule holds was accepted on 22 December (ADR-0083 Amendment B) and never built; 37 was held
   for it. The label "no network" needs both words to be true on Linux.
4. **Row 20 adds two fields.** `last_note` holds the note and the check's output in one text today. It must keep saying that for old
   windows, so the note alone needs a field too. A new window reads 8 and 9 when either is set, else `last_note`.
5. **ADR-0212: a team with its roles, and the flows in force, already have their messages.** A joining machine says them today, and
   ended flows too. Leaving ended flows behind is a change in the node only (`EventSink`, beside `says_card`). I take it.
6. **Row 14's reason** is a word from the list `agora status` uses now: `revoked`, `no_copy`, `diverged`, `broken`, `schema`,
   `other_group`, `newer`, `no_commit`, `address`, `signer`, `terminal`, `trust`, `link`, `folder`. A word a window does not know shows
   "not ready" alone. The node says it on a change, and at most once an hour to renew the time.
7. **Row 19: the address the hub sees** may be a router's, not the machine's. Such a machine still counts as not answering.
8. **The SSH row's words** are `port_held`, `signin_refused`, `host_key`, `unreachable` and `other`; empty is "the tunnel is up, or there is
   none". `port_held` must be told as both of its causes: ssh says the same for a port in use and for a server that forbids forwarding.
   `host_key` may be a key that changed, so its text never says "unknown" alone. Nothing else of what ssh printed leaves the hub.

## Order

1. The proto, the golden fixtures (one for each new message and for each message that got a field), the capability words, the two error
   codes with their texts in both languages, and `docs/specs`. Nothing states a capability yet.
2. Then each builder states a capability in the commit that builds it.

`frame::is_replica` covers 10 to 16 today; it must take 18 and still not 17.

## What each build step still owes

- Row 14, row 17 and the SSH row: a test that no window gets in a snapshot what it does not get as an event (the browsers of an agent only
  with that agent; the standby's state and the tunnel in the owner's full window only, an unscoped member's not).
- Row 12: the hub takes no `JobChanged.resources` from a node.
- Row 16: a word that is missing or not known shows today's label, never a stronger one.
- Row 19: the addresses go to standbys only and are untrusted data at the reader.
- Row 18: the node looks at the operation, header, host, expiry and nonce again, whatever the hub looked at.
