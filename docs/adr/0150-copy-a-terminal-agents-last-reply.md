# 0150. Copy a terminal agent's last reply
Status: Accepted, option A, WrongStack first (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K6)
Date: 2026-12-03
Proposed by agent-86 for GitHub #1263 (the maintainer's), step B of board task t-930. It adds a window command, its answer (schema) and a
manifest section, so it waits for the maintainer's decision. Nothing here may be built before then.

Builds on ADR-0042 and ADR-0091 (the node reads a terminal agent's own session file for usage), ADR-0060 (it finds which file is the
agent's), ADR-0049 (who may watch an agent: the projects a member or viewer was granted, `crates/agora-hub/src/scope.rs`) and the OSC 52 offer card of step A (`docs/security/threat-model.md` T106). It changes
no published message.

## Context

A full-screen terminal agent (WrongStack, Claude Code, Codex) answers in replies of hundreds of lines. In the web window such a reply
cannot be copied in one go (#1263):

- the program has mouse reporting on, so a plain drag goes to the program;
- Shift+drag selects only what is on screen, and the program redraws on scroll, so a long reply is copied in pieces, with the padding
  at line ends;
- the terminal's scrollback does not hold it either: a full-screen program draws on the alternate screen, which has no history.

Step A (on main, 26c9f40bb) lets a program offer a whole multi-line reply with OSC 52, shown and copied only on the person's Copy.
That helps only where the agent offers its reply itself, and none of the three does that by default.

The node already reads each of these agents' own session files, which hold the conversation: WrongStack's
`~/.wrongstack/projects/*/sessions/*/*.jsonl` (`message_appended` records with the message), Claude Code's and Codex's session files
(for usage and, for Codex, its session id). It reads them only for usage numbers and ids today; the text never leaves the node.

The reporter's workaround is a script outside Agora that reads the last assistant message from the session file over SSH.

## Options

**A. "Copy last reply" from the session file (recommended).** A kind's manifest names, in a new `[reply.file]` section, how its
session file marks an assistant message and where its text is (the same reader as `[usage.file]`: a glob, a `select`, a path). The
window's agent menu and the command palette get **Copy last reply**. It asks the node with a new command (`AgentLastReply`, the agent's
id) and gets back the text of the agent's last reply: the assistant text after the last person's message, joined in order, without tool
calls or tool output, at most 256 KiB (cut at the end with a mark), or a stable code when there is none (`agent.no_reply`) or the kind
has no `[reply.file]` (`agent.reply_unsupported`). The window shows it in step A's card (whole text, line count, the shell warning) and
copies it only on Copy.
- Who may: whoever may watch the agent's terminal (the granted projects of ADR-0049's scope, the same check as `TerminalSubscribe`). It is text they could already read on screen.
- Where it goes: node to window through the hub, like terminal bytes, never stored on the hub and never in the event store; the hub's
  audit records that it was read (who, which agent), not the text.
- What it is: untrusted text written by a model. It is never typed anywhere, and the card refuses what step A refuses (controls other
  than line breaks and tabs, bidirectional and invisible characters).
- Cost: the node's worker reads the reply from the start of the person's last turn: it looks back from the end of the session file
  8 MiB at a time, at most 64 MiB (a long autonomous turn with large tool output can be tens of MiB: 21 of 806 local Claude Code turns
  were over 8 MiB, the longest 36 MiB), then reads forward from that turn a line at a time, so it holds at most two steps and one cut
  line (16 MiB) at once. A turn that began further back, or on a longer line, gives `agent.no_reply` and stops the search of older
  files.

**B. A plain-text transcript view.** The node serves the whole conversation as text and the window shows it in a pane where ordinary
selection, Ctrl+A and Ctrl+C work. It answers more than #1263 asks (any earlier reply, search) but sends far more text through the hub,
needs paging (as ADR-0089 does for chat agents) and a reader for each kind's whole format, not only its assistant messages. Better as a
later step on top of A's reader if people ask for it.

**C. Only step A.** Rely on agents offering their replies with OSC 52. It needs nothing more from Agora, but no agent does it by default,
so #1263 stays open for the agents people use.

**D. Read the screen.** Rebuild the reply from what the emulator drew. Rejected: the alternate screen keeps no history, a redraw
rearranges it, and detection rules forbid reading the viewport for anything but state (AGENTS.md).

## Recommendation

A, with `[reply.file]` for WrongStack first (its record shape was checked on blackview on 2026-12-03, keys only), then Claude Code and
Codex once their assistant records are checked on a real version. C ships today (step A). B stays possible on A's reader.

## Open questions for the maintainer

1. Accept A (a new command and answer in `schema/`, a new manifest section, engine 14)?
2. "Last reply": the assistant text after the person's last message (recommended), or only the very last assistant message (shorter, but
   misses text written before a tool call in the same turn)?
3. Show the card before copying (recommended: the same check as step A), or copy at once on the menu click (the click is the person's
   say-so, but the text is not seen first)?

## Build order (when accepted)

1. Schema: `AgentLastReply` and its answer, golden fixtures; error codes in `docs/specs/error-codes.md`.
2. Node: the `[reply.file]` reader beside the usage reader, its bounds, tests with fixture session files; WrongStack's manifest.
3. Window: **Copy last reply** in the agent menu and the palette, through step A's card; tests and screenshots in both themes.
4. Claude Code and Codex manifests after their records are checked on real versions; threat model T106 extended.

Codex is built with engine 15: `person_text_type` distinguishes its input and output parts. A pending turn in the newest readable file blocks fallback to an older reply.

Claude Code is built with engine 16 (`person_origin`, `person_skip_flags`): it writes its own notices in the person's role (a
background task's end, a helper's report, skill text, a compaction summary), and on 27 local transcripts (2.1.334, keys only) taking
them as the person's gave a different reply at 39% of the points where the agent had written text. Only `origin.kind = "human"`, or a
record with no origin that is not flagged, starts a reply.

WrongStack is built with engine 30 (`person_result_type = "tool_result"`, t-5520 S4b): 1.8 sometimes writes a note of its own (a text
part with no origin) beside its tool results in one `user` message, which the plain rule took as the person's and cut the reply there.
A message holding tool output is never the person's.
