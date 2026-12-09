# 0161. An agent says in one line what it is doing
Status: Accepted (the maintainer, 2026-12-06, to agent-191: "hepsine evet", option (a), with its additive schema)
Date: 2026-12-06

Proposed 2026-12-06 by agent-197 (3D Office, round 5; the lead, agent-191, asked for chat and adapter agents' words first). Accepted
2026-12-06, option (a); its field numbers are reserved in its schema step, not by this text.
Schema step (agent-197, 2026-12-06): [the supplement](../reviews/2026-12-06-adr-0161-activity-schema-supplement.md), `AgentActivity`
in `commands.proto`, `AgentSnapshot.activity` = 63, events-stream frame kind 7 `AGENT_ACTIVITY`, capability `agent.activity.v1`
([protocol.md](../specs/protocol.md), "An agent's activity line"). Build: node, hub, then window.
Node step (agent-197, 2026-12-06): `agora_node::activity` and `ChatBoard::activities`; the node offers `agent.activity.v1` and sends
the line to a hub that agreed (none does until the hub step).
Hub step (agent-197, 2026-12-07): `agora_hub::activity`; the hub agrees on `agent.activity.v1`, keeps each running agent's line in its
projection, fills `AgentSnapshot.activity` and sends the frame to the windows that see the agent's state.
Window step (agent-197, 2026-12-07): `apps/web/src/net/activity.ts`; the web window keeps each running agent's line from the snapshot
and the frame, and a working agent without a task says it ("Editing …/src/main.rs") on its desk tag, its Places and "Just now" rows
and the Agents list's second line, through `visible` (`scripts/e2e-activity-line.mjs`). The TUI and the phone are the later step.
TUI step (agent-22, 2026-12-07): `crates/agora-tui/src/activity.rs`; the terminal client keeps each agent's line in the snapshot it
holds (the snapshot's `AgentSnapshot.activity`, then each `AGENT_ACTIVITY` frame until the next snapshot), and a working agent without
a task says it under its state in the inspector and the plain list, and in its tab's title where the program set none; the agent's words
are made plain first.
Phone step (agent-188, 2026-12-07, t-3874): the web window's phone layout says it the same way, only for a working agent without a
claimed task: first on its row's second line (the facts after it are cut first, so the row keeps its size) and in its own page's top
bar. With it every client says the line.
Home step (agent-197, 2026-12-09, t-4699): Home's agent card says it too, after a request it waits on and ahead of its terminal's last
line (`components/AgentTile.tsx` `activity`); before it a live window's Home showed no line for a working agent.

Builds on ADR-0090 (rich chat entries: tool calls with a kind, paths and status; plans with steps), ADR-0022 (performance budgets),
ADR-0024 (simplicity), the secret cut every chat entry gets on the node (`ChatBoard::redact_text`, #1147), and the Office audit
([2026-12-05 audit](../reviews/2026-12-05-office-audit.md), round 5).

## Context

A person reads the Office (and the Agents list, the phone, the TUI) to learn who needs them and what each agent does. For "what it
does" every surface has only the task an agent took on the board. An agent working without a task reads only `Working`. The window's
code was written to show a chat agent's first line from its tile's `preview` (`office/model.ts` `agentDoing`), but a live window's
`preview` is always empty (`net/view.ts` `tiles`); only the demo fills it (found 2026-12-06, follow-ups).

The words exist on the node: a chat (ACP) or adapter (L3) agent's stream already carries structured tool calls (`ChatEntry`: a
`ToolKind`, the files it touches, a status) and plan steps with their status. A window reaches them only by subscribing to one agent's
chat (`ChatSubscribe`), which the conversation pane does. A terminal agent with `[hooks]` reports its state through hooks; its screen is
never read for this (AGENTS.md: detection reads only the live bottom, and the Office never reads a screen at all).

## Options

**(a) The node keeps one activity line per agent and sends it when it changes.** From the agent's structured stream only:
- the newest tool call in progress: its kind and its first path, as data (`kind = edit`, `path = src/auth.rs`); the window words it
  from its locale (`Editing src/auth.rs`). No agent free text in this form.
- else the plan step in progress: its text, the agent's own words, cut for secrets as a chat entry is, at most 120 characters.
- else none (the window says the state, as today).
A terminal kind could later give the same line from a hook event (a tool about to run), never from its screen; not in this step.
Carried as an additive event (the agent id, the kind, the path, the step text, since when) and the same on the agent's snapshot, behind
a node capability, so an old hub or window ignores it. Bounded: at most one change per agent every 2 s (the latest wins, coalesced on
the node), and a change only when the line differs. The hub keeps the latest line per agent in memory, next to the agent's state; it is
not written to the event store, and a hub restart starts with none until the next change. Never on the terminal path.

**(b) The window subscribes to the chat of every agent the Office or the Agents list shows.** No schema change, but each window then
pulls every chat agent's whole stream (16 KiB tool outputs, diffs) to show one line: agents × clients of traffic the budgets
(ADR-0022) forbid, and the phone pays most.

**(c) Leave it.** The task is the only "what it does"; a working agent without a task reads `Working`. The Office audit counts this as
its largest remaining gap for chat agents, the kind the maintainer runs most often in parallel.

## Recommendation

(a), in two steps: the node line and its message with the web surfaces (desk tag, Places row, "Just now", the Agents list's second
line), then the TUI and the phone. The hooks source for terminal kinds is a later decision.

## Security

- The line is untrusted agent text (a path, a step's words): shown through `visible` like every agent text, never as markup, and never
  used to decide anything (no approval, no detection, no routing).
- The step text is cut for the node's secret values exactly as the chat entry it comes from; a path is shown as the chat shows it.
- A viewer's window (ADR-0106) gets the line only where it gets the agent's state today.

## Consequences

- Each window learns what every chat and adapter agent does without opening it; a terminal agent still says its task or its state.
- A new event and snapshot field (additive), a node capability, Fluent words per tool kind, golden fixtures; nothing published changes.
- The node holds one small string per agent; the hub one per agent in memory.
