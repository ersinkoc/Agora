# 0168. A terminal agent's conversation in a Chat view, read from its own session file

Status: Accepted 2026-12-10, with the schema of decisions 3 and 4 (the maintainer's explicit answer to agent-224, 2026-12-10: "ADR-0168 + şema")
Date: 2026-12-10

Accepted with the schema of decisions 3 and 4; the open questions' proposed answers stand.

Proposed by white/agent-106 for board task t-5520 (the maintainer's request, 2026-12-09). Builds on
[ADR-0038](0038-chat-transcript-stream.md) (`chat.subscribe`, `ChatEntry`, the bounded ring),
[ADR-0090](0090-a-structured-agents-conversation-is-complete.md) (rich entries: thinking, tool calls with status, plans),
[ADR-0089](0089-the-chat-history-survives-the-node-and-is-read-in-pages.md) (paging, live redaction),
[ADR-0042](0042-usage-from-agent-files.md) and [ADR-0060](0060-agent-session-ledger-and-resume.md) (which session file is the
agent's), [ADR-0150](0150-copy-a-terminal-agents-last-reply.md) (`[reply]`: reading the conversation from that file),
[ADR-0049](0049-team-mode-users-roles-and-audit-first.md) (who may watch an agent), [ADR-0041](0041-signed-routed-commands.md)
(typing into a terminal agent) and [ADR-0022](0022-performance-budgets.md) (budgets). It changes no published message.

## Context

The maintainer wants a terminal agent (Claude Code, Codex, WrongStack and the like) to keep running in its terminal while the same pane
also shows its conversation in our own chat UI, beside Terminal, Files and Changes.

What exists:

- A structured (ACP) agent already has all of it: the node keeps a ring of `ChatEntry` items, `chat.subscribe` streams it, entries carry
  thinking, tool calls with status and output, plans and diffs (ADR-0090), and older entries are paged (ADR-0089).
- A terminal agent has none of it. Its conversation exists only as a screen. The node already reads the agent's own session file,
  bound to this run by ADR-0042 point 2 and ADR-0060, for usage, and since ADR-0150 for **Copy last reply**, with `[reply]` rules that
  tell the person's turns from the tool's own notices (engines 14 to 16).
- `agent.prompt` already types text and Enter into a terminal agent, behind the typing grants of ADR-0041.
- Screen detection (`blocked`) opens the agent from Needs you. An actionable request card requires a waiting permission hook (ADR-0200, layer 1).
- `chat.subscribe` for a terminal agent today answers with an empty ring that never fills: the node only checks that the agent exists.

The session file holds the whole conversation in a stable, structured form. The screen does not: a full-screen program redraws on the
alternate screen, which keeps no history, and detection rules forbid reading the viewport for anything but state.

## Decision

1. **The node builds `ChatEntry` items for an L1 agent from the session file its run is bound to.** A new manifest section
   `[transcript]` (engine 27) names the file's format: `format = "claude-code.jsonl.v1" | "codex.rollout.v1" | "wrongstack.jsonl.v1"`.
   Each format is one parser in `agora-node`, chosen by name; no code is written per agent, only per file format, and a new agent that
   writes a known format needs only its manifest. The section needs `[usage.file]` (the file and its binding) and `[reply]` (the
   person's turns, including `person_origin` and `person_skip_flags`), so the Chat view and **Copy last reply** agree on what the person
   said. An unknown format name refuses the manifest, as an unknown key does today.

   What a parser makes, using only `ChatEntry` fields that exist (ADR-0038, ADR-0090):

   | In the session file | `ChatEntry` |
   |---|---|
   | The person's message (by `[reply]` rules) | `CHAT_ROLE_USER`, `CHAT_KIND_TEXT` |
   | The agent's text parts | `CHAT_ROLE_AGENT`, `CHAT_KIND_TEXT`, parts of one message joined |
   | Thinking, when the file holds its text | `CHAT_KIND_THOUGHT` (8 KiB cap; collapsed in the window) |
   | A tool call and its result | one `CHAT_KIND_TOOL_CALL` entry, updated in place by `entry_id`: `call_id`, `text` = name and input as JSON, `status`, `output` (16 KiB, head and tail) |
   | A todo or plan tool's list | `CHAT_KIND_PLAN` with `plan_steps` |
   | An edit tool's change, where the file carries it | `CHAT_KIND_DIFF` with `path` |
   | The tool's own notices, records the format does not know, lines that do not parse | nothing (skipped, never guessed) |

   Tool output, plans and diffs are collapsed by default in the window, as for ACP agents. Real field names per format are written
   down from the agents' current versions (keys only, no real text) in the build step, as ADR-0150 did; fixture files are synthetic.

2. **The same `chat.subscribe` serves it, unchanged.** The entries go into the agent's existing ring (500 entries or 256 KiB,
   ADR-0038), with ADR-0090's caps, and reach followers on the existing stream. Bulk text stays out of the event store and the hub
   keeps nothing (ADR-0038, ADR-0022). The node replaces its own known secret values before an entry is sent, as ADR-0089 Amendment A
   does for every entry, with the same residuals.
   - **Entry ids are positions.** An entry's id is derived from where its record sits: the bound file's ordinal for this run (from 1)
     in the high bits and the record's byte offset in the low 40 bits. Reading the file again gives the same ids, so a follower that
     reconnects, or a page read later, never shows a record twice, and ids increase as ADR-0038 needs. A tool result updates the entry of
     its call (its id), as ADR-0090 allows.
   - **First look.** When the first follower subscribes, the node fills the ring from the end of the bound file, reading back the way
     ADR-0150 does (8 MiB at a time, at most 64 MiB, at most 16 MiB held), and then follows appended bytes.
   - **History is the agent's own file.** The node does not copy a terminal agent's transcript to its own disk (ADR-0089 decision 8
     stays: it keeps out terminal agents). `chat.history` (ADR-0089 decision 4, unchanged messages) is answered for such an agent by
     reading further back in the same file, with the same page bounds (200 entries, 256 KiB). When the agent's tool deletes or rotates
     its file, the earlier part is gone: the page answers with `more = false` and the window shows that the history starts there.
   - The terminal agent's own **Start again** and resume (ADR-0060) bind a new file or keep the old one by the existing rules; entry ids
     follow the file ordinal, so the Chat view of a resumed run continues.

3. **The window shows a Chat view for a kind that has a transcript.** The pane head gets **Chat** beside Terminal, Files and Changes
   for an agent whose kind says so. The node says it with a new field `bool transcript = 13;` on `AgentKind` (schema, additive; an old
   node sends false and the window shows no Chat view). The node also offers the capability `chat.transcript.v1` so a hub and a window
   can tell a node that serves terminal transcripts from one that answers the empty ring of today.
   - The **composer** sends through `agent.prompt`, which types the text and Enter into the terminal, with the same typing grants and
     approvals (ADR-0041). The person's message then appears in the Chat view when the agent's tool writes it to its file, not before:
     the view shows what the agent received, never an echo of what was typed. While it waits, the composer shows the text as sent.
   - **Approvals** the terminal asks for show as the request cards they already are. The Chat view shows no approval of its own and
     cannot answer one.
   - **The terminal stays the source of truth.** The Chat view is a view: it never holds the terminal back, never reads its screen,
     and an empty or broken file only leaves the view empty, with the reason (`agent.transcript_unavailable`, a new error code and a
     locale string). Switching between Chat and Terminal does not restart or resize anything.
   - Text from the file is untrusted (a model and its tools wrote it): shown as plain text or sanitized Markdown, never as HTML, never a
     link the window follows by itself (ADR-0038).

4. **Detection is unchanged.** The agent's state still comes from the live bottom of the terminal buffer. The transcript never feeds
   detection, approvals, the mesh, or `agent.prompt`.

5. **Who may watch.** `chat.subscribe` and `chat.history` keep their scope: the projects granted to a member or viewer
   (ADR-0049, `crates/agora-hub/src/scope.rs`), the same check as `TerminalSubscribe` and `AgentLastReply`. The text is what the person
   could already read in the terminal, but a session file can hold more than the screen showed (earlier turns, full tool output, thinking),
   so the hub's audit records that a transcript was opened (who, which agent), never its text, as ADR-0150 does.

6. **Cost (ADR-0022).** Parsing happens on file change, never per terminal frame, and never in the PTY, VT or fan-out paths.
   - The node reads a transcript only while at least one follower watches that agent's chat. With none, only the usage reader runs, as
     today.
   - While watched, a worker checks the bound file's size and modification time every 250 ms (one metadata call) and parses only the
     bytes appended since its saved offset, at most 4 MiB per second per agent; a burst beyond that is read on later ticks. A tool call's
     updates are coalesced to one entry update per 150 ms (ADR-0090). Lines over 16 MiB are skipped, as in ADR-0150.
   - The build step adds a benchmark of the parser over a synthetic 64 MiB session file, and a check that a busy terminal's frame rate
     and input latency are unchanged while its Chat view is open, with the result in the commit message.

## Security

The new threat-model row, added to `docs/security/threat-model.md` when this is built (T129):

| Threat | Mitigation |
|---|---|
| A terminal agent's session file read for the Chat view (ADR-0168): someone outside the agent's scope reads its conversation; the file shows secrets the agent printed or read; the agent (or anything that can write the file) writes records that mislead the window or make the node read another file; a huge or malformed file costs the node | **Scope:** the same check as watching the terminal (ADR-0049); the hub relays and audits the opening, and stores no text. **Secrets:** the node's own known secret values are replaced before any entry is sent (ADR-0089 Amendment A, same residuals: secrets the node does not hold cannot be found, and the view can show tool output and thinking the screen had scrolled past). **Which file:** only the file bound to this run by `[usage.file]` and ADR-0042 point 2 / ADR-0060; the glob is the node's manifest, which a hub cannot change; no path is ever taken from file content; links are not followed past the manifest's folder. **Untrusted text:** rendered as text, never HTML or a followed link; never typed into a terminal, never routed to the mesh or detection; a record can only mislead the Chat view of its own agent. **Cost:** read only while watched, 4 MiB/s per agent, lines over 16 MiB skipped, ADR-0090 caps per entry and the ring bound. |

A confined agent (ADR-0050 and later) can write its own session file; that only changes its own Chat view. The node reads the file with
its own permissions and never writes it.

## Alternatives considered

- **Read the screen and rebuild the conversation.** Rejected: the alternate screen has no history, redraws rearrange it, and detection
  rules forbid reading the viewport for anything but state.
- **Fully declarative record paths in the manifest** (as `[reply]` does) instead of named formats. It keeps "no code per format", but
  the three formats differ in shape (Claude Code puts tool calls and results as parts of messages, Codex as records of their own,
  matched by id), so the rules would grow into a small language. Named formats keep the manifest short and the parsers testable;
  `[reply]`'s person rules are reused, so only the record shapes are code.
- **Run the agent in ACP mode instead.** Not all of these agents offer it, and the maintainer wants the terminal to keep running.
- **Copy the transcript to the node's disk (ADR-0089) for terminal agents too.** It would survive the agent's tool deleting its file,
  but doubles the disk and the secret surface for text the agent already keeps. Can be a later decision.

## Open questions for the maintainer

1. Accept the new `AgentKind.transcript` field (13), the capability `chat.transcript.v1`, the manifest section `[transcript]` with named
   formats (engine 27) and the error code `agent.transcript_unavailable`? These are the only schema and contract changes.
2. Show thinking (collapsed) when the file holds its text, or leave it out of the terminal agents' Chat view? (Proposed: collapsed, as
   ADR-0090 does for ACP agents.)
3. History from the agent's own file only (proposed), or copy it to the node's disk as ADR-0089 does for structured agents?
4. Build order Claude Code first, then Codex, then WrongStack, then the rest (agy has no known session file yet)?

## Build order (when accepted)

1. Schema: `AgentKind.transcript`, the capability, the error code, golden fixtures; `docs/specs/protocol.md`,
   `docs/specs/error-codes.md`, `docs/specs/agent-manifest.md` (`[transcript]`, engine 27).
2. Node: the transcript reader beside the usage and reply readers, position ids, first look, follow while watched, paging from the
   file, redaction; the `claude-code.jsonl.v1` parser with synthetic fixtures; `agora-fake-agent` writes a session file in that format
   for e2e; the benchmark above. Threat model T129.
3. Window: the Chat view in the pane head, the composer through `agent.prompt`, the empty and unavailable states, screenshots in both
   themes, locale strings.
4. Codex, then WrongStack, each with its parser, fixtures and manifest.

## Built

- Steps 1 to 3 (t-5520 S1 to S3): the schema, the node's reader and `claude-code.jsonl.v1`, older pages from the file, the window's
  Conversation view in the pane, the full-size view and the phone, and `scripts/e2e-terminal-chat.mjs`.
- Step 4a (t-5520 S4a): `codex.rollout.v1` (engine 28). Current Codex runs its commands as JavaScript cells of one `exec` tool, so the
  reader names a cell's one tool and its command or files when the cell gives them as plain text, and otherwise shows the code. It
  never runs a cell. Codex's own context blocks in the person's role are not the person's.
- Step 4b (t-5520 S4b): `wrongstack.jsonl.v1` (engine 29), the Claude Code reader's message parts with WrongStack's lower-case tool
  names. Its manifest's `person_origin` (`message.origin = "user_input"`) leaves WrongStack's own notes out of the person's turns,
  for **Copy last reply** too. A message holding tool results is read for them alone.
- Claude Code's edit hunks (t-5520): a result's `toolUseResult.structuredPatch` gives the file's diff after the call's end, shown
  under the Edit's row as an ACP agent's diff is. A Write that made a file reads "Wrote <file> · N lines" from its own `content`. No
  session on gmktec uses a todo tool (Claude Code 2.1.345 offers none outside team mode).
- Claude Code's todo list (t-12000): a `TodoWrite` call states its whole list, so it is read as the agent's plan (`CHAT_KIND_PLAN`,
  each step's `content` and status) beside its call's step, numbered after the line's parts. Each list is a plan entry of its own at
  its place, never replacing an earlier one as an ACP agent's plan does: which list a read sees first depends on where the read began,
  so only this gives the same entries on every read. The window shows the newest plan and folds earlier copies, and the ring keeps
  only the newest 8 plans from the file (t-12009), so older copies never push the conversation out. Measured with 150 lists of 8 steps
  between 150 turns of text: the 8 plans take 7,736 bytes, and turns 25 to 149 stay (what goes is pushed out by the `TodoWrite` steps'
  own arguments, about 1,087 bytes each). Its keys are not seen in a real session: they are taken from Anthropic's published Agent SDK
  reference (`TodoWriteInput`), as no session on the project's machines holds one, and the fixtures are synthetic. Claude Code's Task
  tools, its default where its todo tools are offered at all, change one task per call: Amendment B makes their plan.

## Amendment A: the first piece is numbered from the file's start (2026-12-11, t-5520)

Agreed with agent-224, the project leader, who reports it to the maintainer. Decision 2's ids stay places, except one: the first piece
of the run's first file takes `position(1, 0)`, the file's start, when its line starts in the file's first 8 MiB (a line before it,
such as a usage or snapshot record, gives none). The first look, the ticks and an older page all number it so from the file's first
bytes, before and after a node restart. A window then knows from the oldest entry that nothing comes before it and offers no **Load
earlier messages**. No message changes. An older window keeps the button, and its first ask finds nothing.

## Amendment B: Claude Code's task list is folded across lines, per read (2026-12-20, t-12009)

Accepted by the maintainer (2026-12-20, through agent-224: "önerilerine evet"). Decision 1 reads each line alone. Claude Code's Task
tools change one task per call, so one line cannot state their list: a `TaskCreate` result names the new task's id, and a `TaskUpdate`
names a task by that id. For these tools alone, a read keeps state across lines:

- The reader still reads each line alone. A `TaskUpdate` call, and a result line whose one result's `toolUseResult` holds a `task` or
  a `tasks` list, give a change piece numbered after the line's parts. It is internal to the node and never shown as it is.
- A fold (`agora_adapters::transcript::Tasks`) takes one read's pieces in file order. It remembers which task tool each call called
  (at most 64 calls) and pairs a result with its call: `TaskCreate` makes the task, waiting; `TaskGet` gives it as it is; `TaskList`
  replaces the list. A result whose call it did not see is dropped, never guessed from its shape (an older Claude Code's helper tool
  was named `Task`). A `TaskUpdate` changes a known task, removes it (`deleted`), or makes an unknown one only when it names its
  subject. Each change that alters the list becomes the whole list as the agent's plan, at the change's place; as for `TodoWrite`,
  each is an entry of its own, and the window shows the newest and folds the rest. A read builds only the newest 8, and the ring keeps
  only the newest 8 plans from the file: a window that already holds an older one keeps it, folded, and a new subscriber is not sent
  it. A plan that leaves the ring by any path leaves that count too, and only a plan is ever taken out for it. A terminal agent's ring
  is not saved to disk, so a node's restart brings back none of these plans. Measured with 64 tasks changed 300 times between 300
  turns, the 8 plans take 60,920 bytes and the newest 246 turns stay, by first look and by the ticks alike (the ring's 500 entries are
  what bound it). At most 64 tasks, ids of at most 64 bytes and subjects of at most 1 KiB (a longer one is skipped, never cut).
- The fold begins again with each first look, which first reads the 1 MiB before its window for lines that name a task tool (for the
  list alone), and carries on with the ticks. Each page folds its own lines, so an older page's plan can list fewer tasks than the
  newest plan.
- Known limit: a task made before the read began (more than 1 MiB before a first look's window, or before a page's start) shows only
  once an update names its subject or a `TaskGet` or `TaskList` result lists it, so after a node restart or a reopened file the newest
  plan can list fewer tasks than Claude Code has.
- The keys are those of Anthropic's published Agent SDK reference (`TaskUpdateInput`, `TaskCreateOutput`, `TaskGetOutput`,
  `TaskListOutput`), not seen in a session (t-11616). A record of another shape gives no change, so the calls stay steps. The fixtures
  are synthetic. A person's real-turn check is owed (`docs/backlog/follow-ups.md`).

No schema or protocol change.

### Build note: WrongStack's todo list uses the same fold (2026-12-21, t-12403)

WrongStack's `todo` tool names rows (`input.todos: [{id, content, status}]`), but a call is not the whole list, so Amendment B's fold
makes its plan as well. The keys and the rule are read from WrongStack 1.8.19's source, not from a session, and the fixtures are
synthetic.

- The rows a call names come first, in its order, with its words and status. Rows it leaves out are kept after them while they are not
  completed. A completed row that is left out goes, so a list that was all completed starts afresh. Only the first row in progress
  stays so; WrongStack sets the others back to waiting. An id named twice is two rows.
- A row without an id, a content or a known status makes WrongStack refuse the call, so that call changes nothing here. A row with an
  empty content is left out.
- The first look's 1 MiB before its window is read for `todo` calls too. The limits are Amendment B's.

Where the plan can differ from WrongStack's own list:

- **Kanban.** Under a managed Kanban binding a row's status follows its card, which no `todo` call says. The plan shows the status of the
  last call that named the row.
- **A call that failed.** The call is read, not its result, which holds counts only. A call WrongStack turned down for a reason the
  reader cannot see still changes the plan until the next one.
- **A list emptied without a call** (`/todos clear`, a new topic). No `todo` call says so, so the open rows stay in the plan and are
  kept beside the next call's rows.
- **A row from before the read began** shows once a call names it, as a task does.

The exact list would come from WrongStack itself, in its host reports (ADR-0190): asked of its developer. Its chat version already
sends the whole list as an ACP plan and does not use this fold.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- The threat-model row is T132 (`docs/security/threat-model.md`), not T129 (which is ADR-0166's, as ADR-0169 already says).
- The pane head's "Chat" view is named "Conversation" in the window (`locales/en/web.ftl`, `chat-log`).
- Amendment A (the first piece numbered from the file's start) has no Status line; it is built (`ea977733f`). Listed for the lead.

Build note (t-12392, 2026-12-21): Claude Code 2.1.352 moves a running conversation into a new file at a login change; the new file
begins with copies of the old file's records, each marked `forkedFrom: {sessionId, …}`. The usage reader binds both files to the run
(t-12333), so the Chat view read the earlier turns twice, from the old file and again from the copies. A copied record whose
`sessionId` names one of the run's own files is now no piece (`agora_adapters::transcript::copied_from`), so each turn shows once,
from where it was first written; a copy of a session the run does not read (a conversation it was resumed from) is shown as before.
A first look at a moved file looks at the file it was copied from first, so a view opened after the move holds the earlier turns, and
the task list goes on from them; an older page that meets only copies goes on in the earlier file.
That costs one look for each move, each at most 64 MiB, bounded by the number of files a run may have. Limit: when the earlier file
is gone or cannot be read, its copies in the moved file stay hidden, so those turns are not shown.
Since t-13531 the copies of a deleted file's turns are shown. Build note (t-13973, 2026-12-23): when a view already had some of those
turns, an older page reads the ones before them from the copies (`copies` in `terminal_chat.rs`). The node keeps the places of the
records it gave (at most 8,192 an agent, hashes only, in memory; past that the middle of the longest file goes, never its ends). A copy
names its record by `messageUuid`, so one that was given keeps its id, and one between two such records gets an id between theirs: the
ids stay in order. Limits: a window whose oldest turn is one of the places that went can see a turn near it twice or miss one; copies
longer than 64 MiB end the history where the window stands. After a node's restart nothing is known of the deleted file and the
copies are the newer file's own turns. This change was tested with made-up files: the `messageUuid` mark was not seen by it on a real
moved conversation.
Copy last reply already read the newest of the run's files, the moved one.
