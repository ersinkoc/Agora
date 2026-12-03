# 0147. An idle agent is told when messages wait for it
Status: Accepted (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K5)
Date: 2026-12-02
Decided with it (K5): default on; the 20 s grace and the 5-minute repeat as proposed; point 5 only if it fits without a schema change.

Built (2026-12-03): points 1 to 4, 6 and 7 (`agora_mesh::broker::Mesh::unread` and the read marks, `crates/agora-node/src/mesh_notice.rs`,
`crates/agora-node/tests/mesh_notice.rs`; the rule as built is in `docs/specs/mesh-tools.md`, "Telling an idle agent"). **Point 5 is
not built:** the agent's state in the snapshot has no field for a count, so showing it needs a schema step; it waits for one. What the
proposal left open was settled so:
- An `ask`'s answer counts as read on its own, without moving the mark: an older message the agent was never handed stays unread.
- Unread counts `message`, `ask`, `reply`, `handoff` and `task_accepted` items; a `presence` or `delivery_failed` notice does not (every
  agent joining or leaving a project would otherwise prompt every idle agent there).
- The ids are joined with ", ", the rest is "and K more"; a sender id longer than 64 bytes or not of the shape the node or the hub
  gives (`[A-Za-z0-9][A-Za-z0-9._-]*`, optionally after one `<node>/` of the same shape) is counted among the more, never written
  ("K agent(s)" when none is plain).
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
   `[Agora] N new message(s) for you from agents on this project (from: <ids>). Read them with the agora-mesh inbox tool.`
   `<ids>` are at most three sender agent ids, as the node or hub assigned them, with "and K more" after them. No message body,
   subject, reference or path is ever part of it.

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
- A structured fake agent idle with two unread messages gets exactly one notice, with the right count and sender ids and no body text.
- No notice goes out while the agent works, needs you, is in `inbox_wait`, or is inside the 20 s grace.
- A second notice comes only after new messages arrive, or 5 minutes later.
- A terminal fake agent with ready and typed rules gets the notice typed and entered. With a dialog on screen nothing is typed. With
  foreign keys in the box no Enter is sent.
- `mesh.tell_idle = false` stops all notices.
- The read mark survives a node restart and a resume.
- A message body holding control characters or an approval-like text never reaches the agent's input.
