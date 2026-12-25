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

## Amendment A: the line counts the plan's steps (t-12306)

Status: Accepted 2026-12-21 (the maintainer, about 21:45, relayed by agent-224: "Yes, add it"), option (a), with its additive schema,
in 0.3.93. The question he answered: add two fields to the activity message, `plan_done` and `plan_total`, memory only, never in the
event store, an older window ignores them. The protocol bound of 999 (decision 1) is not his number: agent-58 proposed it and the
leader, agent-224, agreed, as headroom for a node that raises its own step limit without a new hub.
Proposed 2026-12-21 by gmktec-ubuntu/agent-58 (51c861d90).
Schema step (agent-58, t-12306 S1): `AgentActivity.plan_done` = 9 and `plan_total` = 10 in `commands.proto`, golden fixtures
`agora.v1.AgentActivity.plan`, `.plan_only` and `agora.v1.Snapshot.plan`, and the older-peer check in
`crates/agora-protocol/tests/agent_activity.rs` ([protocol.md](../specs/protocol.md), "An agent's activity line"). Build: node, hub,
then window.
Window step (S4): Home's Working card draws the line and "2 of 5"; the counts are `AgentTileModel.plan`, apart from the line's words.
Date: 2026-12-21
Task: t-12306

### Context

[ADR-0024](0024-simplicity-and-visual-quality.md) Amendment D decision 7.4 makes Home's Working list cards, and each card shows "a
progress line where the agent reports a plan (steps done of all, never invented)". The approved mockup draws it as a thin brand line
with "2 of 5" beside it. The follow-ups row "Home's Working cards have no progress line yet" (t-12121) records why it is not drawn:
- the window's snapshot (`AgentSnapshot`) holds no plan;
- this ADR's line carries the step in progress as words (`step`), not a count, and no step at all while a tool call is the line;
- a plan's steps reach a window only through one agent's open chat (`ChatSubscribe`, `ChatHistory`, a `CHAT_KIND_PLAN` entry).

The node already holds what a count needs, in the place the line is read from. `Transcript::source` reads the newest plan this turn
reported (`plan` with `plan_turn` equal to the turn), for every agent on the chat board. That covers an ACP agent's `plan`, an adapter's
plan item, and a terminal agent's todo list read from its session file (ADR-0168: Claude Code's `TodoWrite` and its task tools, which
land in the same `plan` slot through `ChatBoard::upsert_plan`). A plan holds at most `MAX_PLAN_STEPS` (64) steps.

### Options

**(a) Two counts on the line.** `AgentActivity` gains `uint32 plan_done = 9` (steps whose status is COMPLETED) and
`uint32 plan_total = 10` (all steps), both 0 when the turn reported no plan. The node fills them from the same plan it reads `step`
from, under the same lock, by counting statuses. No text is read, so there is nothing to redact or cut. It does so whatever the line
says: a tool call, a step, or nothing else (see decision 3). The rest is unchanged: the frame (`AGENT_ACTIVITY`, kind 7), the
snapshot's `activity` (63), the 2 s pacing, the equality check (a changed count is a changed line), the memory-only rule, and the
capability (`agent.activity.v1`).

**(b) The window reads each Working agent's chat.** One `ChatHistory` page per Working card, read again whenever its line changes, to
find the newest plan entry. That costs one node transcript read per card per change, and a long turn of tool calls pushes the plan out
of the page, so the count goes missing or stale. This ADR's option (b) was turned down for the same agents × clients cost.

**(c) Leave it.** The cards stay without the line the mockup shows, and the follow-ups row stays.

### Recommendation and decisions, if (a) is accepted

1. **Counts, never words.** `plan_done` ≤ `plan_total` ≤ 64 as the node sends them (its plan's step limit). The protocol's bound is
   999: the hub clamps `plan_total` to 999 and `plan_done` to `plan_total`, as it cuts the other fields again, and a window does the
   same before drawing.
2. **Only this turn's plan.** The plan is the one the line already uses. A plan from an earlier turn (Claude Code's list left from
   before the person's last prompt) counts nothing, so a card never shows a list the agent has not stated in the turn it works in. An
   agent that states its list again in the new turn has a count again.
3. **A count alone is a line.** While the turn has a plan, a frame carries the counts even when no tool call runs and no step is in
   progress (the agent writes its answer, or every step is done). The clear stays a line with no tool kind, path, tool, step and
   `plan_total` 0, whatever `plan_done` says (done without a total is not a plan). An older hub or window reads a counts-only frame as a clear, so it shows nothing, which is today's behaviour.
4. **What draws it.** Home's Working card (ADR-0024 Amendment D 7.4) draws the brand progress line and "2 of 5" from the locale, only
   when `plan_total` > 0. Every other surface that says the line is unchanged. The TUI and the phone may draw it later, each with
   its own design read.
5. **Version skew.** An older node sends 0 and 0, so no line is drawn and nothing is guessed. A window of this version under an older
   hub gets the counts only once the hub passes them on (the hub rebuilds the message field by field).

### Security

The counts are numbers the agent reports about its own plan. Like every activity field they are untrusted, shown only, and never used
to decide anything (no approval, detection, routing or ordering). A viewer's window gets them only where it gets the line.

### Consequences

- Two fields on `AgentActivity`, new golden fixtures (none edited), and `docs/specs/protocol.md`'s "An agent's activity line" updated.
- Node: `chat/activity.rs` (the source counts) and `activity.rs` (`Raw`, `cut`, `is_clear`). Hub: `activity.rs` (the cut and the clear).
  Web: `net/activity.ts` and the Working card. The TUI only keeps compiling.
- Cost (ADR-0022): one pass over at most 64 step statuses per working agent per look, under the lock the look already takes, and no
  allocation. The frame grows by at most 4 bytes.
- The follow-ups row leaves in the window step's commit, with a vitest, an e2e on the fake agent's plan, both themes, Classic and high
  contrast, the Docker visual, a `scripts/reachable.json` row and agent-272's design read. agent-249 reviews the schema, node and hub
  steps.

## Amendment B: a terminal agent says which tool runs

Status: Accepted (2026-12-25 by the maintainer, option (a); proposed 2026-12-22 by agent-36, asked for by agent-305)
Task: t-13513

### Context

The ring round an agent's logo turns while it works and gives signs of it, and stands still after two minutes without one (t-13513). An
agent whose tool only waits (a mesh `inbox_wait` of up to 30 minutes, a remote job) gives none. For a chat agent the window can say
"Waiting for inbox_wait, 6 min", because this ADR's line lasts as long as its call. For a terminal agent it can only say "Quiet 6 min",
and most agents are terminal ones. The node hears of every tool call there already: Claude Code and Codex run a hook before and after it
(`PreToolUse`, `PostToolUse`, ADR-0118), and the report is read for its state only.

### Options

- **(a) The hook's report also names the tool, and the node sends the line it already has a message for.** `AgentActivity.tool` with
  `since_ms`. No schema change.
- **(b) Read the tool from the screen.** Turned down by this ADR: never from a screen.
- **(c) Leave it:** "Quiet N min" for every waiting terminal agent.

### Decisions, if (a) is accepted

1. **The name only.** Two manifest keys under `[hooks]` say where the event's input holds the tool's name and the call's id
   (`tool = "tool_name"`, `call = "tool_use_id"`), so a new kind needs no code. `agora agent report` sends these two words and nothing else
   of the input: never the arguments, the output or a path. The node keeps a name of at most 64 bytes on one line, hidden characters
   escaped; anything else is no tool. The hook's command line stays as it is, because Codex asks the person to trust a changed one again:
   the two keys reach the command through the run's environment.
2. **When it starts and ends.** The event before a call adds it, the event after it removes it by its id (calls run side by side; the line
   is the newest that still runs). All are dropped at the turn's end, at a new prompt, when the agent asks for permission, when its state
   stops being working for any other reason (its screen corrects a lost hook, ADR-0118 decision 4) and at its exit or restart.
3. **A lost "after".** The next call's start drops a call without an id. One with an id stays until one of the ends above, so a lost event
   can name a finished tool until the turn ends. The words are shown only beside an agent that has given no sign for two minutes, and an
   agent that goes on gives signs, so a stale name is seen only where nothing newer is known. At most 16 calls are kept per agent.
4. **No traffic per call.** The existing pacing holds: at most one frame per agent every 2 s, the newest line, none for an equal one.
   Besides, a terminal agent's call is sent only once it has run for 10 s, so short calls send nothing. (One agent here made 2,424 calls,
   at most 23 in a minute; half of its tool waits ended within a second and nine of ten within 18 s.) It stays memory only, behind `agent.activity.v1`.
5. **Where it shows.** Where a chat agent's line shows today, and in the ring's words. An older node sends none: "Quiet N min" stays.

### Security

The name is the agent's own word: untrusted, shown as text, never used to decide anything (no approval, state, routing or wake). It can
tell a viewer which tool or MCP server an agent uses, as a chat agent's line does today; it goes only to windows that get that line, so a viewer
also reads the private name a person gave an MCP server. No setting hides activity lines today; one that comes later hides these too. The
report keeps its token and session check (ADR-0118), so another program cannot name a tool for the agent.

### Consequences

Node: the report's two words, the open calls per agent, one more source for `Activity::lines`. CLI: `agora agent report`. Manifests:
Claude Code and Codex, each checked against a captured hook input. No hub, schema or window change. The report path is a hook on every
call, so its cost is measured before and after (ADR-0022). Not measured: how often either program loses an "after" event.

### As built (t-15492)

- **A third key.** Which event is before a call and which after it is data too: `call = "start"` and `call = "end"` on a
  `[[hooks.event]]`, beside `[hooks] tool` and `call` (engine 55). Without it the node would have to know the tools' event names.
- **The environment.** `AGORA_HOOK_TOOL` and `AGORA_HOOK_CALL` hold the two paths, beside the run's report token and removed with it. A
  test holds both kinds' hook commands byte for byte to what they are without the keys.
- **An "after" that names no call ends every call.** The hook reads at most 64 KiB of its input, and an event with a longer output is
  cut before its call's id. Saying nothing is safer than naming a tool that is over. A call begun by an input that long is not named.
- **Any report that is neither before nor after a call ends all of them** (a new prompt, a question, a stop, one the node held back
  too), and so does any state but working, wherever it comes from. After an approved question its tool is not named until the next call.
- **The newest call that has run for 10 s is the line**, so a short call beside a long one does not take its place.
- **Claude Code's transcript** already gives a running call for some agents (ADR-0168). That call wins, and the plan's counts stay.
- **Looking costs no wait.** The link asks the supervisor only when it is free; while it is busy the last tools stand.
- **Cost of the hook**, debug build on Linux, 200 runs each in turn: a 200-byte input 4.67 ms before and 4.70 ms after (median), a
  60 KB one 5.18 ms and 5.54 ms.
- **Checked inputs.** Codex: both words, on 0.172.0 and 0.174.0. Claude Code: both words in both events on 2.1.354, with the same id
  (agent-36, against a loopback server, names of keys only). A command it runs in the background gives its "after" at once, so it is not
  named. Not looked at: a subagent's calls; one whose "after" never comes stays until the turn ends.
- **A call that failed.** Claude Code then sends `PostToolUseFailure` with the same id, and no `PostToolUse` (2.1.354 to 2.1.357, a
  command that ends with 1 and a file that is not there). Its manifest has that event as an "after": the one hook entry this
  amendment adds. A refused call sends `PermissionRequest`, which ends every call, and nothing after it. Esc during a command
  sends no event at all (2.1.354 and 2.1.357, the interactive window, watched for 12 s), so the state settles by the screen as before
  and the new event never says "working" for a turn the person stopped.
- **Codex leaves some ends unsaid** (0.179.0 on macOS, `codex exec`, agent-36). A command has its `PostToolUse` with the same id whatever
  it ends with. An MCP tool that answers with an error, a picture that is not there and a shell command that Codex turns into an edit
  have none. So its manifest lists the tools whose end is said (`[hooks] ended_tools`): commands, and the two mesh tools that wait,
  `inbox_wait` and `ask`. Only they are named, and any call that begins ends the one before. If one of the two mesh tools itself fails,
  its name stands until the next call or the turn's end. Not looked at: several calls at once, and the interactive window.
