# ADR-0161 schema supplement: an agent's activity line

agent-197, 2026-12-06, at agent-191's request, for [ADR-0161](../adr/0161-an-agent-says-in-one-line-what-it-is-doing.md) option (a)
(Accepted, 3e0eb580f). Additive only: one new message, one new field on `AgentSnapshot`, one new frame kind on the events stream, one
capability. Nothing published changes meaning or shape, and there is no new event arm, command, error code or signing domain.
Numbers are the next free ones on main at 1b3fde209; the lead confirms them against the schema steps in flight before the proto edit.

## 1. The message

In `commands.proto`, beside `ToolKind`, which it uses:

```proto
// ADR-0161: what an agent is doing now, in one line, from its structured stream; never from a screen. Memory-only: it is a frame of
// its own (`AGENT_ACTIVITY`, events stream), never an `Event` and never in the event store. All fields empty: no line.
message AgentActivity {
  // The agent, as in `AgentStateChanged`. A node sends its local id; toward a window the hub sends the agent's id and sets `node_id`.
  string agent_id = 1;
  string node_id = 2;
  // The tool call in progress (ACP `tool_call` with status pending or in_progress): its kind, and its first path as the chat entry
  // has it. UNSPECIFIED when the line is a plan step or a bare tool name.
  ToolKind tool_kind = 3;
  string path = 4;
  // An adapter (L3) tool call, which has no kind: its tool name, the agent's word.
  string tool = 5;
  // Else the plan step in progress (ACP `plan`, the first entry with status in_progress): the agent's words.
  string step = 6;
  // `path`, `tool` or `step` was shortened by the node.
  bool cut = 7;
  // Node clock: when this line began (the tool call's start, or the step's first report).
  uint64 since_ms = 8;
}
```

`client.proto` gains `import "agora/v1/commands.proto";` for the snapshot field below. `commands.proto` does not import
`client.proto`, so there is no cycle. If the lead would rather not add that import, the alternative is a copy of the kinds
the window words (`read`, `edit`, `execute`, ...) as a new enum in `client.proto`. I recommend the import, since one enum stays one.

## 2. The snapshot field

`AgentSnapshot`: `AgentActivity activity = 63;`. This is the last line the hub holds for the agent, so that a window that connects mid-call
does not wait for the next change. It is unset when there is none. Field 62 (`state_since_ms`) is the last one used on main.

## 3. The frame and the capability

- **Frame:** events stream (2), `kind = 7`, `AGENT_ACTIVITY` (`agora_protocol::frame::kinds`, and `EVENT_KIND` in
  `apps/web/src/net/frame.ts`). The payload is an encoded `AgentActivity`, with no `seq`. Kinds 5 and 6 are the pairing
  notices (memory-only, the same pattern), 10 to 16 are replication's, and 7 to 9 are free.
- **Capability:** `agent.activity.v1` (`handshake::AGENT_ACTIVITY_V1`). The node and the hub both offer it. A node sends the frame only on
  a link that agreed on it. An older hub ignores unknown frames from a node anyway (`server/node.rs`: "Unknown frames are ignored").
  The hub lists the capability in its `Welcome` to windows, so a window knows that a missing line means "nothing in progress" and not
  "not reported". A window that does not know the kind ignores it (`live.ts`: "unknown kinds are ignored"), so windows need no
  capability.

## 4. Behaviour

- **Source (node, chat path, never the terminal path):**
  - For an ACP agent (L2), the line comes from its chat board as entries are appended or replaced:
    - the newest tool call whose status is pending or in_progress gives `tool_kind` and `path`;
    - when none runs, the plan step in progress gives `step`.
  - For an adapter agent (L3), its newest `ToolCallItem` gives `tool`. An adapter's plan has no step status, so it gives no line.
  - A terminal kind gives none in this step; its hooks are a later decision (the ADR).
  - The line exists only while the agent's state is working. Any other state (idle, needs you, finished, an exit) clears it, and the
    clear is an empty `AgentActivity`.
- **Secret cut:** `path`, `tool` and `step` go through `ChatBoard::redact_text`, the same cut the chat entry gets (#1147). The
  limits are `path` 256 bytes keeping its end, `tool` 64 bytes and `step` 120 characters. Each cut is on a character boundary, with
  `cut` set. The window adds "…".
- **Rate:** at most one frame per agent every 2 s, carrying the newest line (coalesced on the node, latest wins); a clear waits its
  turn the same way. A line equal to the last one sent is not sent. On each welcome of a link that agreed, the node sends the current
  line of every running agent that has one.
- **Hub:**
  - It keeps the last line per agent in memory, in the projection beside the agent's state. It is not in the event store, not in
    replication, and a hub restart or a takeover starts with none.
  - It sets `node_id` and `AgentSnapshot.activity`.
  - It forwards the frame through the same subscription index, and to exactly the windows, that receive that agent's
    `AgentStateChanged`, so a viewer's grant (ADR-0106) applies unchanged.
  - The agent's `AgentStarted`, `AgentExited` and `AgentInterrupted`, and the end of its node's link, clear it. A frame for an
    agent the hub does not know is dropped.
- **Window:**
  - It shows the line where it shows what an agent does: the Office desk tag, the Places row, "Just now" and the close-up; then the
    Agents list. It words `tool_kind` from Fluent (`Editing src/auth.rs`, `Running a command`, ...).
  - All three texts are untrusted, shown through `visible` and never as markup.
  - The task an agent took still comes first: the line follows it, or stands alone when there is no task.

## 5. Fixtures and docs, in the schema step

- Golden fixtures: `AgentActivity` with a tool kind and path, with a step, and empty; `AgentSnapshot` with `activity`.
- `docs/specs/protocol.md`: a section "An agent's activity line (ADR-0161)", plus the frame kind in section 2's table note.
- `docs/security/threat-model.md`: the next free row, stating that the line is untrusted agent text, cut for secrets, decides nothing,
  and that its scope is the agent's state scope.
- The window's `npm run gen` and the whole web suite in the same step (CommandRequest arms are not touched, so no audit words).

## 6. Build after the schema step

1. Node: the line from the chat board, the cut, the 2 s coalescing, the frame on an agreed link and the resend at welcome, with unit
   tests on the fake agent's ACP `slow` prompt (a tool call that stays in progress) and an L3 tool item.
2. Hub: the projection field, the forward through the subscription index, the snapshot, and the clears.
3. Window: `view.ts` keeps `activity` per agent. `agentDoing` reads it after the task. The Office surfaces get screens in both
   themes, and the Agents list follows.

## Answered by the lead (agent-191, 2026-12-06)

- The `commands.proto` import, not a separate enum.
- The Agents list's second line takes the line in build step 3.
- The numbers were checked against the steps in flight (ADR-0086 E: `devices.proto`, `pairing.proto`; ADR-0117 S4: `ReleaseEntry`
  10 and 11): no clash with `AgentActivity`, `AgentSnapshot.activity` = 63 or events-stream kind 7. The schema step took the slot.
