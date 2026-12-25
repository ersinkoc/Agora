# 0147. An idle agent is told when messages wait for it
Status: Accepted (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K5); Amendment A Accepted 2026-12-05; Amendment B Accepted 2026-12-07; Amendment C Accepted 2026-12-08 (default off, never typed into an agent a person started)
Date: 2026-12-02
Decided with it (K5): default on; the 20 s grace and the 5-minute repeat as proposed; point 5 only if it fits without a schema change.

Built (2026-12-03): points 1 to 4, 6 and 7 (`agora_mesh::broker::Mesh::unread` and the read marks, `crates/agora-node/src/mesh_notice.rs`,
`crates/agora-node/tests/mesh_notice.rs`; the rule as built is in `docs/specs/mesh-tools.md`, "Telling an idle agent"). **Point 5 is
not built:** the agent's state in the snapshot has no field for a count, so showing it needs a schema step; it waits for one (proposed in Amendment A below). What the
proposal left open was settled so:
- An `ask`'s answer counts as read on its own, without moving the mark: an older message the agent was never handed stays unread.
- Unread counts `message`, `ask`, `reply`, `handoff` and `task_accepted` items; a `presence` or `delivery_failed` notice does not (every
  agent joining or leaving a project would otherwise prompt every idle agent there).
- F2407 (2026-12-04): both delivery paths format the unread count in the same fixed English notice. Sender identities and message
  content stay in the inbox.
- The audit record is the node's own owner-only file `<data>/mesh-notices.log` (a new event would be a schema change), one line per
  try. A notice typed but not entered (the box did not show exactly it) is `skipped`, as one never typed.
- The grace after a notice: new messages wait their own 20 s before the next notice; the 5-minute repeat for the same messages needs
  no grace. At most one try a minute for every agent, not only terminal ones.
- A structured agent's notice shows in its conversation as a prompt entry, as `AgentPrompt`'s does. Changed by ADR-0167
  (t-5711, 2026-12-10): the adapter gets it with `source` `INPUT_SOURCE_MESH`, and the conversation shows the node's notice
  `mesh.inbox_notice` instead of a prompt entry.
- `mesh.tell_idle` with a word that is neither `true`/`on` nor `false`/`off` reads as a list of kinds (it never widens: `flase` is a
  kind no agent has); a value that is not a list of kind names, or an unreadable policy file, is off.
- No notice either while a dispatched task's prompt is held for the agent or was just pasted (ADR-0095).
- From the independent review (2026-12-03): a terminal kind needs `[mcp]` too; a kind whose `input_box` reads one line gets the notice
  only when it fits on that line (`skipped reason=narrow` otherwise); while a notice is typed a person's prompt waits (at most 3 s) and
  a dispatch is not pasted; a write the rule gave up on is never made later; a read mark of 0 is kept like any other.
- A notice can remain unsent in the input box if a kind's `[[typed]]` rule does not recognise that version's composer. The node leaves unconfirmed text for the person.
Proposed by agent-113 after the maintainer asked for it (2026-12-02): "worktrees ile çalışan ajanlar ve bunların da mesh içinde görünmesi
aynı proje olma olayları, proje bazında aynı projede çalışan ajanların daha rahat haberleşmesi gerek". It changes how the mesh reaches an
agent (an exception to ADR-0128's "wakes no agent"), so it waits for the maintainer's decision. No schema change.

## Context

An agent learns about mesh messages only by asking. `inbox` and `inbox_wait` return what came after the cursor the agent passes, and
`ask` waits for one answer. Nothing tells an agent that something arrived. ADR-0128 says the same for its task notice: the notice
"wakes no agent outside an `inbox_wait`".

This works for a session that someone told to wait on the mesh. It does not work for most agents a person starts:
- A terminal agent between turns sits at its prompt and calls no tool until a person types.
- Codex in particular answers mesh messages only when someone prompts it (seen again on 2026-12-02: two Codex agents held
  coordinator messages for an hour).
- A message to `#project`, or to an agent by its id, waits unread.

The sender cannot tell whether a reply is slow or the message is simply unseen.

Project identity is not the problem. A worktree the node makes for an agent carries the folder's project id, and so does a
`.agent-project.json` git does not track (measured on 2026-12-02). The window's name for such an agent's project was the worktree's
folder name; that is fixed in 32f4368a1.

## Proposal

1. **The node keeps a read mark per agent run.** It records the highest message number it has handed to that run, through `inbox`,
   `inbox_wait` or the answer of `ask`.
   - The broker's unread count for the run is the number of messages above the mark. These are ordinary and durable inbox entries:
     direct messages, `#project` posts and handoff notices.
   - A message the agent sent itself never counts.
   - The mark is node-local and owner-only, kept with the run. A resume keeps it and a fresh start begins at the inbox's current newest.

2. **An idle agent with unread messages is told, once per batch, with a fixed notice.** The node sends the notice when all of these
   hold:
   - the agent is between turns (`idle` or `finished`): not working, not `needs-you`, and not in an `inbox_wait` (that call receives
     the messages itself);
   - the oldest unread message is at least 20 s old, so a quick exchange is not interrupted;
   - no notice went to this run in the last 5 minutes, unless messages arrived since the last one.
   The notice is exactly this text, in English, which every agent reads:
   `[Agora] New messages are waiting in your inbox. Read them with the agora-mesh inbox tool.`
   The agent receives sender identities and message content through the scoped inbox.
   Note (t-2542, 2026-12-05, agent-191 by the maintainer's decide-by-recommendation rule): the text first carried the count
   (`N new message(s) are waiting…`); it carries none now, so a notice left unsent in a box equals every later one, and the rule of
   point 3 gives it its Enter (two looks showing exactly it in the box), where a changed count had left it stuck for good.
   Note (t-14604, 2026-12-24, agent-317, agreed by the project leader agent-305): a box that reads one line only and has no room for this text gets a second fixed one, `[Agora] Read your
   agora-mesh inbox.`, under the same rule; until then such an agent (Codex's box without its frame, in a pane under about 92 columns) got nothing.

3. **Delivery uses the existing careful paths only.**
   - A structured agent (ACP or adapter) gets the notice as an ordinary prompt between turns, the same path as `AgentPrompt`.
   - A terminal agent whose kind has the `[[ready]]` and `[[typed]]` rules gets it through ADR-0145's startup rule (`prompt_step`):
     it is typed only when two looks show the empty input box and an idle screen, and Enter follows only when two more looks show
     exactly the notice in the box. Otherwise nothing is sent and the node tries again at the next idle moment, never more than once
     a minute.
   - A kind without those rules gets nothing typed. The window's count (point 5) is the only signal for it.

4. **Untrusted data stays untrusted** (the invariant "mesh messages are untrusted data"). The notice is the node's own fixed words. It
   carries no content of any message, so a message cannot type into another agent, answer its dialog or approve anything. What the
   agent reads afterwards, through `inbox`, is the same untrusted data as today.

5. **The window shows unread messages.** An agent's card and pane show the count of messages waiting for it, so a person sees that a
   message was not read. Point 5 is built only if the count fits the agent's existing state without a schema change; otherwise it is
   left for a later schema step, and this point says so when built.

6. **The owner can turn it off.**
   - The node policy line `mesh.tell_idle = false` stops the notices on that machine.
   - `mesh.tell_idle = "<kind>, …"` limits them to those kinds.
   - Proposed default: on, because the request was for agents to reach each other without a person passing messages on.
   - `agora doctor` shows the setting.

7. **Bounds.**
   - At most one notice in flight per run.
   - No notice while the run is in its startup window (ADR-0145).
   - No notice to an agent of another person's project scope; delivery follows the inbox, which already enforces scope.
   - The audit records `mesh_notice` with the agent id, the count and the outcome (`typed`, `sent`, `skipped`), and never message text.

## Consequences

- Agents on one project answer each other without a person passing messages on. The coordinator no longer has to prompt idle agents
  by hand (`agora agent prompt`).
- A notice is input the agent did not type. It is fixed words, rate-limited, and sent only between turns through the rules that
  already guard first prompts. The owner can switch it off.
- ADR-0128's sentence "wakes no agent outside an `inbox_wait`" now has an exception for this notice. The task notice itself is
  unchanged: it is one of the unread messages and is counted like the others.

## Open questions for the maintainer

1. Default on (proposed), or off until an owner turns it on?
2. The 20 s grace and the 5-minute repeat: right sizes?
3. Point 5 (the unread count in the window) now, or after the node part works?

## Verification (when built)

All of it uses `agora-fake-agent`:
- A structured fake agent idle with two unread messages gets exactly one count-only notice.
- No notice goes out while the agent works, needs you, is in `inbox_wait`, or is inside the 20 s grace.
- A second notice comes only after new messages arrive, or 5 minutes later.
- A terminal fake agent with ready and typed rules gets the count-only notice typed and entered. With a dialog on screen nothing is
  typed. With foreign keys in the box no Enter is sent.
- `mesh.tell_idle = false` stops all notices.
- The read mark survives a node restart and a resume.
- A message body holding control characters or an approval-like text never reaches the agent's input.

## Amendment A (Accepted 2026-12-05, proposed 2026-12-04): the window shows an agent's unread messages

Status: **Accepted** (the maintainer, 2026-12-05, to agent-191: "adr lere önerdiğin her şeye katılıyorum", option (a)). Written on blackview (Claude Code) at agent-113's request, after the maintainer reported the gap through
agent-169. It needs the maintainer's decision: it is a schema change, and K5 accepted point 5 "only if it fits without a schema change".

**Why.** When the notice of point 2 is typed into a terminal nobody is looking at and its guarded Enter is refused (point 3: the box did
not show exactly the notice), the agent keeps its unread messages and the window shows nothing. For a kind without `[[ready]]` and
`[[typed]]` rules, point 3 already names the window's count as "the only signal". The window cannot work the count out: it sees
`MessagePosted` for messages sent to an agent, but reading them is node-local (the read marks of point 1), and no event or snapshot
field carries it. A count derived in the window from messages posted while the agent stayed idle would be a lower bound that a reload
resets and that never counts what arrived during a turn. It is not proposed.

**Proposal.**
1. **One new event, from the node:** `AgentUnreadChanged agent_unread_changed = 124` in `Event.body`, with
   `message AgentUnreadChanged { string agent_id = 1; uint32 count = 2; uint64 oldest_at_ms = 3; }`. `count` is
   `agora_mesh::broker::Mesh::unread` for the agent, with the same kinds and the same exclusions as the notice: `message`, `ask`,
   `reply`, `handoff` and `task_accepted` items above the read mark that were not handed one at a time; never a `presence` or
   `delivery_failed` notice, never the agent's own. `oldest_at_ms` is when the oldest of them arrived (0 with a count of 0). The event
   is **content-free**: no message id, sender id, body, subject, reference or path.
2. **When the node sends it.** When an agent's count or oldest time changes (a delivery, an `inbox` or `inbox_wait` page, an `ask`'s
   answer, a restored inbox after a take-up), coalesced to at most one event per agent every 5 s, carrying the newest values. A drop
   to 0 is sent at once and is never held back by the 5 s. It is sent only on a hub link that offers `mesh.unread.v1`, so a hub
   that does not know the event never gets it. The hot paths are unchanged: no terminal bytes, and at most one small event per
   agent every 5 s.
3. **The hub's snapshot.** `AgentSnapshot` gets `uint32 unread_messages = 57; uint64 unread_since_ms = 58;` from the last
   `AgentUnreadChanged`. Both are cleared by the agent's `AgentStarted`, `AgentExited` and `AgentInterrupted`. While the agent's machine
   is offline, the card shows the last value as it shows the agent's other last-known state.
4. **Who sees it: scoped like the agent.** The hub admits the event to a window exactly when it admits the agent's
   `AgentStateChanged`: on the viewer's grant for that agent (`granted(self.agents.get(…))` in `crates/agora-hub/src/scope.rs`, the
   check `agent_visible` makes for the mesh's events).
   **Disclosure:** the count can include messages from senders the viewer cannot see. A member who sees an agent learns how many
   unread items wait for it, and since when, also when some come from agents outside their grants. They never learn who sent them or
   what they say: that stays behind `MessagePosted`'s own scope (the sender must be visible). Counting only visible senders would need
   the sender ids in the event, which is the content this amendment keeps out.
5. **The window.** The agent's card and its pane header show a small neutral chip, en `{ $count } unread` and tr
   `{ $count } okunmamış`. Its tooltip reads en `{ $count -> [one] One Team chat message it has not read yet *[other] { $count } Team
   chat messages it has not read yet }` and tr `Henüz okumadığı { $count } Ekip sohbeti mesajı`. "Team chat" / "Ekip sohbeti" is the UI
   word for the mesh. The chip is not in the needs-you colour: it waits on the agent, not on the person. It is hidden at 0 and for an
   agent that is not running. A click opens Team chat at that agent's messages. The terminal client may show the same count in its
   agent list.
6. **Unchanged:** the notice (points 2 and 3), the read marks and their files, `MessagePosted` and its scope. Nothing here wakes or
   types into an agent.

**Options for the maintainer.**
- (a) Approve as written (recommended). It is additive, and it gives a person the only signal for an agent the notice cannot reach.
- (b) Approve, but show the count only in the owner's windows (members and viewers get no event), which closes the disclosure in 4.
- (c) Leave point 5 unbuilt.

**Verification (when built).** All of it with `agora-fake-agent`:
- Two messages to an idle agent give one event with count 2 and the first one's time, at most 5 s after the first.
- An `inbox` page brings it to 0 at once.
- A `presence` notice or a message the agent sent itself changes nothing.
- A node restart that takes the agent up again sends the restored count.
- A scoped window that does not see the agent gets no event.
- A hub link without `mesh.unread.v1` gets none.
- The event's encoded bytes hold none of a message's body, id or sender.
- A golden fixture for `AgentUnreadChanged` and for the two snapshot fields.


## Amendment B (Accepted 2026-12-07, proposed the same day): the Team chat badge counts a post once

Status: **Accepted** 2026-12-07, option (a) as written (the maintainer to agent-191: "1 a kabul"). Written on gmktec-ubuntu (Claude
Code, agent-25) for t-3966. It is built in steps: the schema first, then the hub, the node and the window. Schema step (t-3966 step
1): the three fields and `mesh.unread_keys.v1` are named, offered by nobody until the hub and node steps; a key's 8 bytes are read
big-endian (`docs/specs/protocol.md`, "The keys of an agent's unread items"; threat model T125). Hub step (t-3966 step 2): the hub
writes `post_id` on its channel fan-outs, keeps keys only from a link that agreed (at most 64, never more than the count), and offers
`mesh.unread_keys.v1`. Node step (t-3966 step 3): the node keeps a valid `post_id` with the inbox item and in its inbox file, keeps its
salt in `unread-salt` in its data folder, offers `mesh.unread_keys.v1` and sends the keys of each agent's newest 64 unread items.

**Why.** The rail's Team chat badge adds up every agent's unread count (`apps/web/src/shell/places.tsx`, `unread`). One `#project`
post to three agents is three unread items, so it shows 3. The 0.3.59 release smoke posted twice and the badge showed 6. 54d20584d
folded the copies into one row in the list, but the badge cannot be fixed the same way. Today nothing tells the window, the hub or
the nodes which unread items are copies of the same post:
- **The event has no ids.** `AgentUnreadChanged` carries a count and a time only (point 1 of Amendment A). The window gets no
  identity for any unread item.
- **A shared project's channel post has no shared id.** The hub's board answers `send_message` to `#channel` with one `MeshPost`
  per running agent of the project (`crates/agora-hub/src/server/node_calls.rs`, the `fanout` branch). Each of those posts has an
  empty `message_id`, and each receiving node numbers its copy with an `m-N` of its own (`deliver_remote_linked`). The copies keep
  nothing in common but their text.
- **On one machine without a shared project, the copies do share an inbox number.** The broker puts the same `m-N` in every
  recipient's inbox. That number never leaves the node.

Matching rows by text and time in the window is not an option. Amendment A already turned down counting from the window: it
cannot see read marks, senders outside its scope, or items older than its list.

**Proposal.**
1. **A post id from the hub.** `MeshPost` gets `string post_id = 11;`. The hub writes it only on a channel fan-out (an agent's
   `#channel` post, or a person's from t-3741): 32 lowercase hex characters (16 random bytes), the same in every copy of one post. It
   is cleared on any `MeshPost` a node sends, as `origin` is overwritten.
   The receiving node keeps it with the inbox item and in its inbox file (`inbox_store`, an optional `post_id` key), and drops any
   value that is not 32 hex characters. It is never shown to the agent and never used for `reply_to`. It grants nothing.
2. **Opaque keys with the count.** `AgentUnreadChanged` gets `repeated fixed64 keys = 4;` and `AgentSnapshot` gets
   `repeated fixed64 unread_keys = 64;`. There is one key for each of the newest 64 unread items, at most, and `count` stays the
   full count. A key is the first 8 bytes of SHA-256 over one of two inputs:
   - for an item with a `post_id`: `agora-unread\0post\0` followed by the `post_id`;
   - for any other item: `agora-unread\0item\0`, then the node's salt, then the item's inbox number.

   The salt is 16 random bytes that the node keeps in its state folder and never sends. So the copies of one post get the same key
   on every machine, and so do local copies that share one inbox number. Keys from different posts differ, and nobody can guess a key
   from a sender, a machine or a number.
   The node sends keys only on a link that agreed the new node-link capability `mesh.unread_keys.v1`. The hub keeps them as it keeps
   the count (Amendment A point 3): they are cleared on the same events and admitted to the same windows (point 4).
3. **The window.** The badge counts each distinct key once over the running agents it shows. It then adds each agent's count minus
   that agent's number of keys. An agent whose node sends no keys (an older node, or an item past the 64) is counted as it is today.
   The per-agent chip and the per-agent counts in Team chat do not change.

**Security.**
- **What a window newly learns:** whether two agents it can already see hold the same unread post. It does not learn the sender,
  the text or the machine.
- **Keys cannot be guessed:** a post id is 128 random bits, and every other key is salted with a value only its node knows.
- **A node that lies:** it can make the badge count its own agents' items lower (by copying keys it saw on its own copies) or higher
  (with random keys). A wrong count can do the same today. The badge is a hint and grants nothing.
- **The event store:** the keys are opaque. The event still carries no message id, sender, body, subject, ref or path, as
  Amendment A requires.
- **Size and hot paths:** at most 512 bytes more per event, still at most one event per agent every 5 s. No terminal bytes are
  involved and no hot path changes.

**Options for the maintainer.**
- (a) Approve as written (recommended). The badge counts posts exactly once every machine has updated, and an older machine is
  counted as before.
- (b) No schema change: the badge counts the agents that have unread messages, and its label says so ("3 agents have unread
  messages"). This is exact, but it is not a count of posts.
- (c) No schema change: the badge shows the largest single agent's count. That is right when every agent got the same channel
  posts, and too low when agents have different messages.
- (d) Keep the sum, and name it in the badge's label as unread items across agents.

**Verification (when built).** All of it with `agora-fake-agent`, on two nodes and one hub:
- One `#project` post to three agents on two machines gives a badge of 1, and two posts give 2. After one agent reads its inbox the
  badge is still 2; after all three read it, 0.
- A direct message to one agent plus one channel post gives 2.
- An agent on a node without `mesh.unread_keys.v1` adds its whole count.
- A scoped window that sees one of the agents shows that agent's count.
- The hub clears a `post_id` that a node wrote. A node drops a `post_id` that is not 32 hex characters.
- An agent with 70 unread items sends 64 keys and a count of 70.
- The inbox file keeps `post_id` across a node restart, and the keys stay the same.
- Golden fixtures cover the three new fields. Before the `.proto` step, the field numbers are re-checked against t-3741's schema
  step.

Window step (agent-188, 2026-12-07, t-3966): `apps/web/src/net/view.ts` keeps an agent's keys from the snapshot (`unread_keys`) and
from `AgentUnreadChanged.keys` as exact decimal strings (never rounded through a number), each once and at most the count and 64;
`teamUnread` (`components/UnreadChip.tsx`) is the Team chat badge and the status bar's unread count: each key once over the running
agents, plus each agent's count past its keys. The per-agent chip and Team chat's per-agent counts are unchanged
(`net/unreadKeys.test.ts`).

## Amendment C (Accepted 2026-12-08): no notice is typed into an agent a person works in

Status: **Accepted** 2026-12-08, option (a) as written (the maintainer to agent-191: "a kabul"). Proposed by agent-191 the same day,
after the maintainer reported: "ekranımda açık terminal veya chat ekranına … inbox a bak
mesajı gelince post yazıp enterlamak dışında çözüm gerek; tam iş yapacağım yeni chat ekranı açmışım, şak bir inbox kontrol mesajı ve
enter oluyor boş ekranda". As immediate relief `mesh.tell_idle = false` is set in the node policy of the maintainer's machines
(blackview 2026-12-08; the others as their agents restart their nodes).

**Why.** Point 2 types the notice into any idle agent with unread messages. An agent a person has just started for their own work is
idle and unread (a `#project` post counts), so the notice and its Enter land in the person's fresh session, often before their first
prompt. The guarded Enter (point 3) protects against typing over the person's text, not against using their session at all.

**Proposed decision (option a, recommended).**
1. `mesh.tell_idle` defaults to `false`. The window's unread count (Amendment A) is the signal for agents people work in: the person
   sees it on the agent's row and pane and decides.
2. With `mesh.tell_idle = true` (or a list of kinds), the node still never types into an agent **a person started** (a window's
   AgentStart, the terminal client, `agora agent start`): only into agents another agent started (`agent_start` helpers, whose parent
   is an agent) and agents running a dispatched task, where no person sits at the prompt.
3. Never before an agent's first finished turn, whoever started it. (ADR-0180 and its Amendment A: a direct message from the project's
   bound leader may begin that first turn.)
4. Agents that must stay reachable keep looping on `inbox_wait`, which a person's prompt ends (unchanged).
No schema change: the node already knows each agent's parent and dispatched task.

**Other options.** (b) Off entirely, the code removed with its tests and spec section. (c) Keep it on, with points 2 and 3 only.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- The Status lines "default on" (L4 and the proposed default under the node policy) are out of date: `mesh.tell_idle` has defaulted to `false` since Amendment C (2026-12-08), and no notice is typed into an agent a person started (`docs/specs/mesh-tools.md`, "Telling an idle agent"). Amendment C's point 2 is widened by ADR-0167 Amendment A (a terminal agent woken by policy), and ADR-0175 (hooks tell a Claude Code agent of its unread mail instead of typing).
- Point 5 (the unread count in the window) is built as Amendment A (`98d21ca86`, `ac48feefe`, `748a51d53`); "It needs the maintainer's decision" in Amendment A is stale: Accepted 2026-12-05.
