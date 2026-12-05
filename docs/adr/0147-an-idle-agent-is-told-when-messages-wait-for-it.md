# 0147. An idle agent is told when messages wait for it
Status: Accepted (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K5); Amendment A Accepted 2026-12-05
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
- A structured agent's notice shows in its conversation as a prompt entry, as `AgentPrompt`'s does.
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

