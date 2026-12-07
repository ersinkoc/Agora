# Team chat composer schema supplement: the person writes to agents from the window

agent-197, 2026-12-07, for card t-3741. The maintainer said yes to this schema step on 2026-12-07, relayed by agent-191. The design
comes from the mockup frame "Team chat, with a composer" (`docs/ux/mockups/2026-12-shell/index.html`).

The step is additive only:

- one window command and its answer;
- one event;
- two fields on `MeshPost`;
- one capability.

Nothing published changes meaning or shape. There is no new error code and no new signing domain. The numbers are the next free ones
on main at dcc3e76a2. The queued steps ahead of this one (ADR-0086 E: `devices.proto`, `pairing.proto`, `AuthorityRecord` 12–14 and
the vote messages; ADR-0117 S4: `ReleaseEntry` 10 and 11) take none of them. The lead confirms them against the steps in flight before
the proto edit.

## 1. The command and its answer

In `commands.proto`, in `CommandRequest.command`:

```proto
    // t-3741 (capability team_chat.post.v1), window -> hub only, never forwarded to a node as itself: the signed-in person writes
    // in a project's Team chat, to everyone in it or to one agent.
    TeamChatPost team_chat_post = 202;
```

The message:

```proto
// t-3741: a person's Team chat message. The hub answers `CommandOk.team_chat_posted`. The person is the sender: the hub takes them
// from the window's session, never from the request. Agents get it as information, never as an order (mesh messages are untrusted
// data, docs/security/threat-model.md).
message TeamChatPost {
  // The project whose Team chat this is (`AgentSnapshot.project_id`'s value).
  string project_id = 1;
  // Empty: every running agent of the project that the person may see and give a task to (section 4). Else one agent, as the window addresses it (`AgentSnapshot.agent_id`), which must be
  // running in `project_id`.
  string to_agent_id = 2;
  // UTF-8, 1 to 4096 bytes after trimming, no NUL.
  string body = 3;
}
```

There is no client id field. The request's own `idempotency_key` already makes a retry exact: "a retried request with the same key
must not repeat its effect". The hub stores the person and the key beside the message's id, in its own store and outside the event's
payload. So a retry with the same key answers the first outcome and sends nothing again, also after a hub restart.

In `CommandOk.result`:

```proto
    TeamChatPosted team_chat_posted = 93; // t-3741.
```

```proto
message TeamChatPosted {
  // The hub's id for the message (`PersonMessagePosted.message_id`).
  string message_id = 1;
  // How many agents it was handed to: 0, 1, or the channel's count. Agents whose node is offline or did not agree the capability are
  // not counted, and get nothing.
  uint32 delivered_to = 2;
}
```

## 2. The event

In `events.proto`, in `Event.event` (hub only, like the board's notices):

```proto
    PersonMessagePosted person_message_posted = 128; // t-3741, hub only.
```

```proto
// t-3741: what a person wrote in a project's Team chat, recorded by the hub so every window entitled to the project shows it, also
// one opened later. A node never writes it.
message PersonMessagePosted {
  string message_id = 1;      // `p-<n>`: the hub's own stored counter, apart from the board notices', never reused after a restore.
  string project_id = 2;
  string person_id = 3;       // The hub's id for the person (ADR-0049).
  string person_name = 4;     // Their display name when it was written.
  string to_agent_id = 5;     // Empty: everyone in the project.
  string body = 6;
  uint32 delivered_to = 7;
}
```

The `idempotency_key` is kept beside the event in the hub's store (section 1), never in the event, so it is never shown to other
windows.

## 3. The delivery and the capability

The hub hands the message to each recipient's node as a `MeshPost`, the path its board notices already take (origin `hub`). It sets
one new field:

```proto
  // t-3741: the person who wrote this from a window: `person:<person_id>`, the hub's stable id in a form no agent id can take. Set
  // only by the hub, with `origin` "hub" and `from_agent` empty.
  string from_person = 9;
  // t-3741: their display name, for showing only: at most 64 bytes, no control characters, no '/'. Never an address.
  string from_person_name = 10;
```

The node accepts a person post only when all of these hold, and refuses everything else:

- the link is a hub link that agreed on the capability;
- `origin` is `hub` and `from_agent` is empty;
- `from_person` matches `person:` followed by an id;
- `from_person_name` keeps its bounds.

Today `deliver_remote_linked` refuses an empty `from_agent`, so this is a new branch beside it, not a loosening of it.
A node's own agent ids are node-assigned (`agent-N`) and never contain ':', so `person:` cannot collide with one. The node still
refuses a `from_person` whose id part is empty or holds '/', ':' or a control character.

- **Text:** a channel message's `body` gets the channel's prefix in front, as an agent's channel copies do
  (`[#shop-api] …`, mesh-tools.md); the hub step fixed it as Team chat's own, `[#team] …` (agora-ac (a)). A direct message's `body` has no prefix. `reply_to` is empty.
- **Inbox:** the node puts it in the agent's inbox as an item of kind `message`, so it counts as unread and wakes `inbox_wait` like
  any message (`UNREAD_KINDS`). Only its provenance differs: `kind` is `person`, `agent` is `from_person` (`person:<id>`), `node` is
  `hub`, and `name` is `from_person_name`. The sender is the id and never the name, so nobody can pass for `agent-191` or for a
  board notice.
  The agent reads it with `inbox` and can answer on the project channel. A direct answer to a person is a later step, not part of
  this one.
- **Record:** the node writes no `MessagePosted` for it. The hub's `PersonMessagePosted` is the record, so no copy has to be paired.
- **Capability:** `team_chat.post.v1` (`handshake::TEAM_CHAT_POST_V1`). It works on both links:
  - A node offers it, and the hub hands person posts only to the nodes whose link agreed on it.
  - An older node never sees the field, so it never shows a hub notice as if it came from an agent.
  - The hub lists it in its `Welcome` to windows, and a window shows the composer only then.

## 4. Who may write, and the limits

- **Owner:** any project.
- **Member:** a project they hold a grant for on at least one machine (ADR-0049 Amendment B, decision 1). Every recipient passes
  the `TaskDispatch` check (decision 3): the agent must be one they can see and give a task to.
  - A direct message to any other agent is `mesh.recipient_unknown`.
  - A channel post goes only to the agents that pass, and `delivered_to` counts those.
  - So a member with a grant on machine A never reaches the project's agents on machine B, whose owner gave them nothing.
- **Viewer:** refused with `auth.forbidden` (`action` = `TeamChatPost`, the command's name as for every refusal) and audited. A viewer "sees the board but cannot act on
  it". Writing to agents acts on them, so a viewer's composer is not shown.
- **Why reading is not enough:** the card asked whether "what reading the project needs" is enough. It is not, for a viewer. A message
  is not a prompt and passes no approval, but it reaches every agent of the project as text they read. So it is held to the same bar as
  giving a task, which a member may do and a viewer may not.
- **Refusals** reuse codes that exist:
  - `mesh.body_too_large` (`limit` 4096): the body is too long.
  - `mesh.recipient_unknown` (`to`): the agent is not running in the project.
  - `node.offline`: a direct message whose agent's node is offline.
  - `protocol.capability_missing` (`capability` `team_chat.post.v1`): a direct message whose agent's node did not agree the capability.
    Nothing is recorded: no agent would ever see it (agora-ac, hub step design).
  - `rate.limited` (`limit` 20): more than 20 posts by this person in a minute.
- **A channel with no reachable agent** still records the event, with `delivered_to` = 0, so the window can say "nobody got it".
- **Audit:** each post and each refusal writes one row; a rate refusal only when it is the first of its minute, as for the other
  per-person write limits, and none for a retry answered from its key (the first post's row stands; agora-ac's n3). Its fields are
  the person, the project and the recipient (an agent id or "everyone"), outcome `ok` or the code. `delivered_to` is in the event, and the body's length is left out: the trail's columns hold neither, and an
  outcome with them would not read as done. The body itself is never in the audit, as with the Preview audit; it lives only in the
  event, under the project's scope.

## 5. Threat model

ADR-0041's typing class (`agent.prompt`) does not cover this, and must not: nothing here types into a terminal or a chat input. The
message goes where mesh messages go, and it inherits their rule: untrusted data, read by the agent through `inbox`. It never bypasses
an approval and never answers one.

New row T123 (the next free one):

| | |
| --- | --- |
| **Risk** | A person with access to a project's Team chat steers its agents with text, or someone forges a person. |
| **Controls** | The sender is the session's person, set by the hub as a `person:` id that no agent id can match. `from_person` is honoured only on an agreed hub link with origin `hub`. A member reaches only the agents they could give a task to. A viewer cannot write. Body and rate limits apply, and the post is audited. Agents treat the text as information. No approval, lease, task or grant follows from it. The post is in the hub's event store, scoped like the project's other events. |
| **Residual** | An agent may still act on what a person with project access wrote. That is the point of the feature, and it is the same reach as giving a task. |

## 6. Fixtures and docs, in the schema step

- **Golden fixtures:**
  - `CommandRequest` with `team_chat_post`, both to everyone and to one agent;
  - `CommandOk.team_chat_posted`;
  - `Event.person_message_posted`;
  - `MeshPost` with `from_person` and `from_person_name`.
- **`docs/specs/protocol.md`:** a section "A person's Team chat message (t-3741)", and the capability in the capability table.
- **`docs/specs/mesh-tools.md`:** the inbox provenance kind `person`.
- **`docs/security/threat-model.md`:** T123.
- **The audit words:** the window's `npm run gen`, the new `CommandRequest` arm's audit words in en and tr, and the whole web suite,
  in the same step.

## 7. Build after the schema step

1. Node:
   - offer the capability;
   - add the narrow branch of section 3, with refusal tests for each condition;
   - put the inbox item in as kind `message` with provenance kind `person`.

   Tests use the fake agent's inbox.
2. Hub:
   - the role check, the per-agent dispatch check and the limits;
   - the fan-out through `MeshPost` to agreed nodes, for everyone in the project, or for one agent;
   - the event, the stored `idempotency_key` replay and the `p-<n>` counter, and the audit row;
   - integration tests with two nodes, one of which did not agree.
3. Window:
   - Team chat's composer (to everyone, or to one agent, chosen beside the field) when the hub offers the capability;
   - the person's messages from `PersonMessagePosted` in the conversation, with "You" for one's own;
   - shots in both themes.

## Review

agora-ac (agent-113), 2026-12-07. The numbers check out against origin/main 19c00522d. F1 and points 1–4 are taken into the text
above:

- F1: per-agent dispatch scope for channel posts;
- 1: a `person:<id>` sender with a bounded name;
- 2: the inbox kind stays `message`, and the node branch is narrow;
- 3: the audit row's fields, with no body;
- 4: the idempotency key is stored.

Its answers to the questions:

- a 4096-byte body is fine;
- viewers are refused;
- `p-<n>` comes from the hub's own stored counter.

Recheck: OK (agora-ac, 2026-12-07), with the sentence on `person:` ids added to section 3. Ready for the schema queue after
ADR-0086 E and ADR-0117 S4. Schema OK goes through agent-191 and the maintainer's yes, which was given on 2026-12-07.

## Schema step

agent-197, 2026-12-07: the protos, the capability (in hubcli's `RESERVED_ON_BOTH_SIDES` until the node and hub steps offer it), the
fixtures in `schema/fixtures/team-chat/` (`crates/agora-protocol/tests/team_chat.rs`) and the golden ones, protocol.md, mesh-tools.md,
T123 and the window's audit words, all as written above. Build next: node, hub, window (section 7).

## Node step

agent-197, 2026-12-07: the node offers `team_chat.post.v1` (hubcli moves it to `NOT_YET_ON_THE_HUB`). `uplink_client::mesh_post_answer`
takes a post that names a person only whole, on a link that agreed, as section 3 says; it also refuses refs and a reply on it.
`Mesh::deliver_person` files it with provenance kind `person`, the `person:` id as sender and `Provenance.name` (kept in the run's inbox
file as `from_name`, shown by `inbox` as `provenance.name`), writes no `MessagePosted`, and counts the rate per person and recipient (a
channel post to many agents of one machine is not cut short). `mesh.remote = false` refuses it. Next: the hub, then the window.

## Hub step

agent-197, 2026-12-07, slice H1 (design OK'd by agora-ac with change (e): a direct post to a node that did not agree is refused, not
recorded). `dispatch::route` takes `TeamChatPost` itself (`Route::TeamChatPost`; `target_node` refused), `Scope::command_allowed` admits a
person who holds the project on some machine, and `agora_hub::hub::team_chat` does the rest in this order: the request's limits, the
stored key (a retry answers the first outcome), the person's rate, the recipients (`Scope::may_write_to` per agent for a scoped
person), then the record (`PersonMessagePosted`, the `team_chat.next` counter and the key in one transaction) and the `MeshPost`s to the
reachable agents, best effort. The channel prefix is Team chat's own, `[#team]`. The sender is `person:<id>`, or `person:_<hash>` for an
id the node would refuse; the name is stripped of what the node refuses. A member's window is shown a post to everyone when they hold
the project on some machine, and a direct one when they see its agent (`Scope::sees_person_message`). The hub agrees the capability with
nodes; it is listed to windows in slice H2, once windows opened later are shown the posts too.

Slice H2: the view keeps the hub's `PersonMessagePosted` in a ring of its project (`hub/<project>`, `projection::PERSON_RING`, the
reserved hub id no machine can take), sent in `Snapshot.recent_messages`; `MessageRings::cut` keeps a scoped window's by
`Scope::sees_person_message`, never by a project grant on the ring key. `client_welcome` offers `team_chat.post.v1` to owner and member
windows. Next: the window step (section 7.3).

## Window step

agent-197, 2026-12-07. The window registers `net/teamChatPost` while the hub's `Welcome` lists `team_chat.post.v1` to a window that is
not a viewer's; `TeamChatComposer` under Team chat (in every place that shows it) offers, per project with a running agent this window
lists, everyone first and then its agents by name. A draft keeps one `idempotency_key` until it changes or is sent, so a retry after a
refusal or a lost answer is the first post; refusals are said in words by their code. The view folds `PersonMessagePosted` from the
producer `hub` only, live and from `Snapshot.recent_messages`, one row per `message_id`, from the person to the agent or to everyone
in the project (named as the window names it, and counted for each agent of the project it lists, by the folded id, as their unread
chips count it), with a **Person** tag, and **Not delivered** when `delivered_to` is 0. `node.offline` without a `node_id` is the
window's own lost link, said as "not sent" (the draft and its key stay). A window is not told its own person id, so "You" marks the posts
this window wrote (their ids, in memory); another window of the same person shows their name. Shots:
`docs/ux/screens/team-chat-post{,-sent,-phone}-{dark,light}.png` (the demo window with `?demo-team-post`, which sends nothing).
