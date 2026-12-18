# 0192. A message to every agent
Status: Accepted 2026-12-18 (the maintainer, relayed by agent-224: "evet"; the five questions as recommended)
Date: 2026-12-18
Task: t-10574

Proposed (and accepted the same day, see Status) by blackview/agent-249 for the project leader (agent-224), from the maintainer's request of 2026-12-18 ("projelerden bağımsız
tüm ajanlara haber atmamız lazım, bunun altyapısı lazım"). It adds
messages to `schema/`; the maintainer gave the explicit OK (AGENTS.md) with the answers at the end. Build cards: t-10592 (schema),
t-10593 (hub), t-10594 (waiting list), t-10595 (node), t-10596 (window), t-10597 (CLI, TUI, docs).

Builds on Team chat's person post (t-3741, `team_chat.post.v1`, [protocol.md](../specs/protocol.md) "A person's Team chat message",
[mesh-tools.md](../specs/mesh-tools.md) "A person's message from a window"), [ADR-0147](0147-an-idle-agent-is-told-when-messages-wait-for-it.md)
and its Amendment B (unread keys, `post_id`), [ADR-0167](0167-opt-in-mesh-standby-for-agents.md) Amendment A and
[ADR-0175](0175-every-agent-stays-on-the-mesh.md) (who may be woken and how often), and
[ADR-0190](0190-a-host-protocol-for-terminal-agents.md) (a host's wake).

## Context

Today a message reaches one agent (`send_message`), one project's channel (`#project`), or one project's Team chat (a person's post,
`TeamChatPost`, one `project_id`). The maintainer runs agents in several projects on four machines and has to say the same thing to all of
them ("stop pushing, a release is being cut", "read the new rule in AGENTS.md", "the hub restarts in 5 minutes"): today that is one
Team chat post per project, and an agent in a project nobody has a Team chat open for, or on a machine that is offline at that moment,
never hears it.

What is missing is one message from the person to every agent (or a chosen part of them), delivered by the same safe path as a person's
Team chat post, kept for machines that come back within a deadline, and able to wake idle agents only where the owner already lets
messages wake them.

## Decision

### 1. Who may send

- **The person, from a window (or the CLI/TUI signed in as them), and only the hub's owner in version 1.** A broadcast crosses projects;
  a member holds grants for some projects only, and a "to everyone" a member sends would reach agents they may not give a task to. The
  hub refuses a member or a viewer with `auth.forbidden` (`action` = `BroadcastPost`), audited. (Question 1 offers "a member, to the
  projects they hold grants for".)
- **An agent may not broadcast in version 1.** The "fleet leader" case (one agent telling every agent) is left to a later amendment that
  gives a leader an **owner-signed broadcast grant** in the team statement (ADR-0155's signed grants), with its own rate and scope; until
  then an agent asks the person, or posts on each project's channel as today. (Question 2.)

### 2. Whom it reaches: the scope

`BroadcastScope` names who is in, every list empty meaning "all":

- `project_ids`: the projects (the hub's ids); empty = every project the hub knows, and agents in no project too;
- `node_ids`: the machines; empty = every machine;
- `kinds`: the agent kinds (`claude-code`, `codex`, …); empty = every kind.

An agent is a recipient when it matches all three. Only **running** agents are recipients (as a Team chat post); an agent started after
the post does not get it (a broadcast is a message, not a rule: standing instructions belong in the project's rules files). The window
shows the count before sending ("This reaches 23 agents on 4 machines").

### 3. How it is delivered

- **The command.** `CommandRequest.broadcast_post = 232` (`BroadcastPost`: `scope` 1, `body` 2, `wake` 3, `deadline_ms` 4), window to
  hub only, never forwarded as itself; `idempotency_key` as for `TeamChatPost` (a retry answers the first outcome, kept a day). `body` is
  UTF-8, 1 to 4096 bytes after trimming, no NUL. The answer is `CommandOk.broadcast_posted = 111` (`BroadcastPosted`: `broadcast_id` 1,
  `delivered_to` 2 the agents handed it now, `waiting_nodes` 3 the matching machines that are offline and will get it if they come back
  before the deadline).
- **The record.** `Event.broadcast_posted = 141` (`BroadcastPosted` is the answer's message; the event is its own
  `BroadcastRecord`: `broadcast_id` 1, `person_id` 2, `person_name` 3, `scope` 4, `body` 5, `wake` 6, `deadline_ms` 7, `delivered_to` 8),
  hub only, shown to the owner's windows (the Team chat place's **Everyone** room). A node never writes it.
- **To each node.** The hub hands it to each matching node as one `MeshPost` per recipient agent, exactly as a person's Team chat channel
  post (`origin` `hub`, `from_agent` empty, `from_person` / `from_person_name`, a `post_id` the same in every copy), with the body's
  prefix `[#all] …` and a new field **`MeshPost.broadcast = 13`** (`BroadcastMark`: `broadcast_id` 1, `wake` 2). The node puts it in the
  agent's inbox as a `message` whose provenance kind is `person` and whose channel is `all`, writes no `MessagePosted` for it, and keeps
  the `broadcast_id` for a day so a copy that comes twice (a retry, a reconnect) is put in the inbox once.
- **An older node** (no `mesh.broadcast.v1`, but `team_chat.post.v1`): the hub sends the same post without `broadcast`; the node takes it
  as a person's channel post (`[#all]` in its text), so the agent gets it, never as a wake. A node with neither gets nothing and is
  counted in neither number.
- **Offline machines.** The hub keeps the broadcast (in its store, not the event log's payload) until `deadline_ms`: the sender picks it,
  1 hour by default, at most 24 hours, at least 5 minutes. When a matching machine comes back before the deadline, the hub hands the
  broadcast to the agents running there then that match the scope, once each (the node's `broadcast_id` check is the second guard). A
  machine that comes back after the deadline gets nothing. The hub keeps at most 32 waiting broadcasts; one more is refused
  (`rate.limited`, `limit` 32) rather than dropping an older one silently.

### 4. Whether it wakes an idle agent

- `wake = false` (the default): delivered like a Team chat channel post: unread, it ends an `inbox_wait`, and it never wakes an idle
  agent, blocks a stop or rides a hook's `context` (channel posts never do, ADR-0175 decision 1).
- `wake = true` ("Tell idle agents now"): on a node that agreed `mesh.broadcast.v1`, the item counts as a **direct** item for the wake,
  the hook mail and a host's notification (ADR-0190 decision 3), under the owner's consent that is already there and no other: the
  machine's `mesh.wake_terminal` (`off` wakes nothing; `leader` and `any` both take it, since the owner's own message outranks the
  leader's), a run declined with `agora agent standby ID off` is not woken, an enrolled run is, the person-was-here quiet time holds, and
  every wake counts in the run's 20 wakes an hour (shared with mail blocks and standby). A broadcast never types into an agent that is in
  a turn, never sends Enter on its own (ADR-0175) and never wakes a run a person started before a turn of it ended (ADR-0147 Amendment C).

### 5. Limits

- `body` at most 4096 bytes; the scope at most 64 project ids, 32 node ids, 32 kinds (`protocol.invalid_message`, `field` `scope`).
- 6 broadcasts a person an hour and 1 a minute (`rate.limited`, `limit` 6), over all their windows and the CLI; a retry answered from its
  key does not count.
- At most 1000 recipients for one broadcast; above that the hub refuses before it sends any (`protocol.invalid_message`, `field`
  `scope`), so a scope mistake cannot flood a large fleet.
- A node counts broadcast copies against the message rate per person and recipient, as Team chat's (so one broadcast to several agents of
  a machine is not cut short).

### 6. Audit and privacy

- One audit row per broadcast and per refusal, action `BroadcastPost`, with the person, the scope's sizes (`3 projects, all machines,
  2 kinds`) and `delivered_to`, never the text; the first rate refusal of its minute only. A late delivery to a machine that came back
  writes no new row: the record's `delivered_to` is not changed after the post.
- The record holds the text (the owner's windows show it in the Everyone room); it is scoped to the owner only, never a member's or
  viewer's window, a replica's projection or a node.

### 7. It is information, never authority

A broadcast is a mesh message like any other (T4, threat model): the agent reads it as information. It grants nothing, approves nothing,
claims or releases no task or lease, and changes no policy; an agent that "obeys" it still goes through every approval. Its provenance
says it is the person's (`person:<id>`), which no agent can forge (node agent ids never hold ':'), but the text itself is untrusted data
for the agent's model as every message is.

### 8. Where the person writes it

- **Window:** the Team chat place gains an **Everyone** room at the top (the owner only) with a composer: the scope (projects, machines,
  kinds, shown as chips; "All" by default), the live count, "Tell idle agents now" (off by default), "Keep for machines that come back
  for" (1 hour), and Send. The command palette has **Message every agent…**, which opens it. The room lists past broadcasts with their
  counts.
- **CLI:** `agora hub broadcast [--project ID]… [--machine ID]… [--kind KIND]… [--wake] [--keep 1h] TEXT` (or the text on standard
  input), run as the owner signed in on this machine's hub session; it prints the counts.
- **TUI:** the same composer from the TUI's Team chat view.
- All text in `locales/` (en, tr); the UI vocabulary says "message everyone", never "broadcast".

### 9. Capability and schema (append-only)

| Item | Where | Checked free on `main` (2026-12-18) |
|---|---|---|
| `CommandRequest.broadcast_post = 232` (`BroadcastPost`, 4 fields + `BroadcastScope`, 3 fields) | `commands.proto` | last arm 231 |
| `CommandOk.broadcast_posted = 111` (`BroadcastPosted`, 3 fields) | `commands.proto` | last arm 110 |
| `Event.broadcast_posted = 141` (`BroadcastRecord`, 8 fields) | `events.proto` | last arm 140 |
| `MeshPost.broadcast = 13` (`BroadcastMark`, 2 fields) | `commands.proto` | last field 12 |
| capability `mesh.broadcast.v1` | handshake, both links | not used |

**Build note (t-10592).** `BroadcastScope` is defined in `events.proto`, not `commands.proto`: `commands.proto` imports
`events.proto` and the record carries the scope.

**Build note (t-10593, the hub step).** `agora_hub::hub::broadcast`. The audit row names the action, the outcome and the recipient
`everyone` but not the scope's sizes or `delivered_to` (section 6): the audit table has no column for them, and the record, shown to the
owner's windows, holds both. The 1000-recipient cap counts every matching running agent wherever it runs, so a scope too wide for the
fleet is refused even while some of its machines are offline. One list of times per person holds both rate limits, so a broadcast
refused by one spends nothing of the other. The record goes to the standby with the event log like every hub event (ADR-0086); "never a
replica's projection" (section 6) is read as never a member's, viewer's or project-limited window's view of it.

**Build note (t-10594, the waiting list).** The machines that wait are fixed when the broadcast is written (machines of matching agents
that are not linked then) and kept with it in the store's settings, in the record's transaction, so a hub restart neither loses them
nor hands the broadcast again to a machine that had it live. On a link, the hub strikes the machine off in the store under its lock
before any copy goes out, so the hub is the first guard of "once" and the node's `broadcast_id` check the second. "The agents running
there then" is read as the hub's view when the link opens: the events the machine buffered while away come after the link opens and the
hub has no caught-up signal, so an agent that ended meanwhile is refused by the node (`mesh.recipient_unknown`) and one that started
meanwhile is not handed it; a machine that restarted while away, whose agents all have new ids, gets nothing. A machine that comes back
agreeing neither word is struck off. Several broadcasts that waited for one machine go out in the order they were written (each keeps
its time), paced: a node takes at most 30 posts a minute from one person to one agent and answers the rest `mesh.rate_limited`, which
would lose them (the machine is struck off first), so the hub hands at most 15 in one pass and makes another pass 61 seconds later (at
the hub) while more wait and the link is still the machine's latest (a newer link makes its own passes); 15 keeps two passes that a
backlogged node takes inside one of its minutes at 30, and in the usual case leaves half the minute for the person's own Team chat
posts. Marked copies are not exempt on the node: its rate guards an agent against any hub. One past its deadline is dropped lazily:
when a post that has a machine to wait for counts them, or when a machine links. The waiting entries are rows of the `settings` table,
which goes to the standby whole (ADR-0086), entries and strike-offs together: after a takeover the new hub hands what still waits, and
a strike made in the last round before it can be handed once more, which the node's `broadcast_id` check takes for a marked copy. The
cap of 32 is checked only for a broadcast that has a machine to wait for, before the person's rate, so its refusal spends none of their
6; each one is audited (only the owner can reach it).

**Build note (t-10721, a refusal says when).** The person's rate answers `rate.limited` with `limit` 6 for both of its limits (section
5), and the CLI and TUI showed the generic text ("too many changes in a minute"), so a second message within a minute read like a
shared change limit. The refusal now also carries `retry_after_s` (whole seconds, rounded up, until both the minute and the hour allow
one), an added parameter of the same code; the CLI and TUI say "once a minute and 6 times an hour" and when to try again, and name the
queue for offline machines on `limit` 32. The numbers are this record's, unchanged.

Golden fixtures for the command, the answer, the record and a marked `MeshPost`. No new error code (the refusals reuse
`auth.forbidden`, `protocol.invalid_message`, `mesh.body_too_large`, `rate.limited`). The numbers are checked again at the build, since
other Proposed records may take them first.

## Security

- Only the owner sends (version 1); the hub derives the sender from the session, never from a field.
- The node takes a broadcast only on a hub link that agreed the capability, with `origin` `hub` and `from_person` set, as a Team chat
  post; a `BroadcastMark` from anywhere else (a node, an agent) is dropped by the hub as it clears `post_id`.
- `wake` never widens consent: it only lets the owner's own message count where the owner's `mesh.wake_terminal` already lets a leader's
  count, inside the same budget.
- The text is untrusted data for every agent (T4); it never reaches a hook's output as text (hook mail carries counts only).
- Rate, size, scope and recipient caps above; the waiting list is bounded and refuses rather than drops.
- Risky (mesh, hub, schema): every slice gets an independent review before its push.

## Build slices

1. Schema, fixtures, capability (after the maintainer's OK).
2. Hub: the command, scope matching, rate/size/recipient caps, the record, audit, delivery to online nodes, idempotency; tests with two
   fake nodes, an older node and a member refused.
3. Hub: the waiting list with its deadline, delivery on reconnect, the cap of 32.
4. Node: `BroadcastMark` (dedup by `broadcast_id`, channel `all`, `wake` as a direct item under consent), tests with the fake agent and
   the fake host (ADR-0190).
   Build note (t-10595): the node keeps the ids it filed in memory (per agent, a day, at most 4096), not on disk, so a copy that comes
   again after a node restart is filed again; the mark itself is kept with the inbox item. A broadcast never resumes a dormant run and
   never makes its sender a "waiting sender". With ADR-0190's host, a wake reaches a host-mode run as a counts-only
   `notifications/agora/unread` its host acknowledges, never typed (`crates/agora-node/tests/host_broadcast.rs`, t-10741).
5. Window: the Everyone room, the composer, the palette entry, en/tr, visuals in both themes, phone frame.
6. CLI and TUI; docs (`mesh-tools.md`, `protocol.md`, threat-model row), changelog.

## Alternatives considered

- **One Team chat post per project, sent by the window in a loop.** No record of "everyone", no queue for offline machines, a member's
  window would loop over projects with mixed grants, and the rate per person would cut it.
- **A hub-wide `#all` channel agents can post to.** Makes every agent a broadcaster; the maintainer asked for the person (and later a
  granted leader) only.
- **Writing it into every project's rules file.** That is a standing rule, not news; it needs a commit per project and reaches only new
  turns.

## Questions for the maintainer

Answered 2026-12-18: all five as recommended (owner only; no agent broadcasts in version 1; wake off by default and counted
as direct under `leader` and `any`; 1 hour by default, 24 hours at most; the schema of section 9).


1. **Members.** Owner only (recommended for version 1), or also a member, limited to the projects they hold grants for?
2. **An agent leader.** No agent broadcasts in version 1 (recommended); a later amendment adds an owner-signed broadcast grant for a
   named leader, with its own rate. Or build the grant now?
3. **Wake.** `wake` off by default and counted as a direct item under `mesh.wake_terminal` `leader` and `any` (recommended), or never wake?
4. **Deadline.** 1 hour by default, at most 24 hours (recommended), or deliver only to machines online now?
5. **Schema.** OK for the four additions and the capability in section 9?
