# 0089. The chat history of a structured agent survives the node and is read in pages
Status: Accepted
Date: 2026-11-19
Amended: 2026-11-24 (Amendment A below: the maintainer's decision on #1147, live redaction)

Accepted: 2026-11-19 (the maintainer's explicit message in the merger chat: "ADR-0089'u kabul ediyorum"). The open questions' proposed answers stand: 30 days and 32 MiB per agent, the node's own known secret values replaced by a marker (unknown secrets in output cannot be found and the ADR says so), export to Markdown later as its own small PR. It builds on ADR-0090 (Accepted): the new entry kinds and fields are what is stored.

Builds on ADR-0038 (the chat transcript stream; it says "persisting transcripts is a separate decision"), ADR-0060 (the agent session
ledger and resume), ADR-0022 (bulk output stays out of the event store), ADR-0053 (forget closed agents). Touches the threat model
(secrets in output) and the invariant "Secrets never leave the node".

Origin: the maintainer wants the chat of a structured (ACP) agent to read like a real coding tool's history: the whole conversation is
there after a reload, after the node restarts and after the agent is resumed.

## Context
- ADR-0038 keeps the last 500 entries or 256 KiB per agent in the node's memory. A client that subscribes gets that ring as a snapshot.
  A node restart loses it, and older entries are gone for good. With ADR-0060 an agent can be resumed after a restart, but its screen of
  conversation starts empty.
- The agent tool keeps its own conversation (for resume), but it is not in a form Agora can page or search, and Agora must not read
  vendor files it does not own for this.
- The transcript holds what the model said and what tools printed, so it can contain secrets (a command printed an environment variable;
  a file with a key was read). The hub stores none, by invariant.

## Decision
1. **The node writes each structured agent's transcript to its own disk,** append-only, one file per agent under the node's home
   (`transcripts/<agent id>.jsonl`), mode 0600 in a 0700 folder, written through the platform layer, never to the hub. One line per
   `ChatEntry` as ADR-0038 defines it, plus a format version in the first line. Writes are batched (at most once per second or per
   64 KiB) and never block the agent or the stream: if the disk is slow or full, entries stay in the memory ring and the node says
   "history not saved" once (a locale string and an error code), it does not stop the agent.
2. **Bounded, with the owner's choice.** Default per agent: 32 MiB and 30 days after the agent closed; a node policy
   `chat.history_max_bytes` and `chat.history_days` lowers (never raises past a hard cap of 256 MiB per agent, 2 GiB per node) the
   defaults. Over the cap the oldest entries are dropped by rewriting the file in chunks (a rotated segment file, not an in-place
   edit), and the file says it was truncated.
3. **Forgetting an agent forgets its history** (ADR-0053): the file is removed with the closed agent's other traces. `agora down`
   does not touch it. A node's `agora history purge` removes all of it.
4. **Paged reads.** A new command `chat.history { agent_id, before_entry_id, limit }` (limit at most 200 entries and 256 KiB per
   answer) returns older entries, newest first, with a flag `more`. It is routed by the hub like `chat.subscribe` and answered by the
   node; the hub keeps nothing. The existing snapshot of the ring stays as it is (older clients are unaffected); a client with this
   capability asks for pages when the user scrolls up. Entry ids are continuous across restarts: the node continues numbering from the
   file's last id.
5. **Resume continues the same history.** When an agent is resumed (ADR-0060) it keeps its agent id and transcript file, and the
   window shows the earlier conversation above a "resumed" marker. A fresh start (ADR-0060 fresh) begins a new file and the window links
   to the old one as "earlier session".
6. **Search is local and later.** A node-side text search over one agent's file may come in a later ADR; this one only pages.
7. **Secrets.** The file is as sensitive as the terminal. It stays on the node, is never sent unless the user's window asks, and the
   values of the secrets the node itself holds (ADR-0084 and the secret store) are replaced by a marker before an entry is written; no
   existing ADR defines redaction of arbitrary output, so this does not claim to find unknown secrets. The
   threat model gets a row: the transcript file read by another local user (mode and folder checks) and by a confined agent (it is
   outside every confined agent's allowed paths).
8. **Terminal agents are out of scope.** A terminal agent's screen stays a screen (ADR-0022); only structured agents get this.

## Open questions for the maintainer
- Default 30 days and 32 MiB per agent? (Proposed: yes.)
- Redact known secret values before writing, or write raw and rely on the file mode? (Proposed: replace the node's own known secret values, and say plainly that unknown secrets in output cannot be found.)
- Export of a conversation to Markdown from the window (a download made by the node)? (Proposed: yes, later, as its own small PR.)

## Consequences
Schema (a new `ChatHistoryRequest`/`ChatHistoryPage` message pair and a capability; golden fixtures; ADR-gated), the node (writer,
retention, continuous ids, resume wiring, purge command, policy keys), the hub (routing only), the web client (pages on scroll up,
"resumed" marker, "history not saved" notice), the TUI (later), docs (`docs/specs/protocol.md`, `docs/ux`), threat model, tests (a
crash during a write leaves a readable file; a full disk does not stop the agent; ids continue after a restart; the file is 0600;
a confined agent cannot read it; paging returns exactly the entries before an id).

## Build order
1. Schema PR (after acceptance).
2. Node writer, retention and paging.
3. Resume wiring and the purge command.
4. Web: pages on scroll up and the markers.

## Build status

- Decisions 1, 2, 3 (the node's side) and 7, and the seeding of decisions 4 and 5, are built ahead of the schema step, as ADR-0104 C1
  (its build step 4, #931) decides: the writer, the bounds and policy keys (both only lower the defaults), retention counted from when
  the agent ended, `agora history purge`, the node's secret values replaced, continuous ids, and a resume or a take-up that shows the
  earlier turns once (an agent's own replay of a loaded session is not shown again). See ADR-0104 "Build status".
- Decision 4, built 2026-12-01 (M3.3, t-639): `ChatHistory` / `ChatHistoryResult` (schema, capability `chat.history.v1`), the node's
  paging from the file (`Store::page`), the hub's routing and scope, and the window's "Load earlier messages" above what the live
  snapshot held. Decision 5's markers, built 2026-12-02: a resume and a fresh start each add the node's own notice to a chat agent's
  conversation (`agent.resumed`, `agent.started_again`), shown by the web window and the terminal client. The terminal client's
  scroll-back, built 2026-12-02 (t-678): the wheel scrolls a chat pane back through what it holds, and at its top asks for the page
  before the oldest entry (`Session::chat_history`), keeping the reader's place, up to 1000 older entries.
- Decision 5, earlier saved session (t-800): a distinct capability-gated `ChatEarlierHistory` command opens the machine's one
  retained predecessor with the same scope, redaction and page budget as `ChatHistory`. A process-salted archive version pins
  each paging stream. The window opens it from the fresh-start notice, and the terminal client's commands open the same
  read-only view. Search remains decision 6.
- Decision 3's "forgetting an agent forgets its history" is built by ADR-0108 (#1104): a forget at the hub reaches a node that offers
  `agent.forget.local` (at once, or when it next connects), which removes the agent's file and its earlier session's and no longer
  offers it for Resume. An older node still leaves the file to retention.

## Amendment A (2026-11-24, #1147): the node's own secret values are replaced in what it sends live too
Status: Accepted (2026-11-24, the maintainer's explicit message in the merger chat: "Yes, redact live too").

**Why.** Decision 7 replaces the values of the secrets the node holds before an entry is **written**. The live chat stream did not:
the ring sent each entry to `ChatSubscribe` followers as it was, so a value an agent printed reached the hub (in transit, as a relay)
and the window while the file masked it. The invariant "Secrets never leave the node" asks for the same replacement on the way out.

**Decision** (the maintainer's answer above). The node replaces its own known secret values (decision 7's: its secret store and the
environment variables its policy passes to agents, ADR-0084) in everything it sends a follower: each entry of the live stream
(every version of an entry that changes in place), the snapshot a new follower gets, and any page or history of the conversation it
sends, with the same rule and residuals as the file. Paging (`chat.history`, decision 4) is built (t-639, 2026-12-01); it serves the
same redacted entries. No schema change: a follower gets the same messages, with `<redacted>` where a value was.

**How #1147 builds it** (for the maintainer's review with that PR).
1. The same rule from the same code: (a) whole values, raw and as JSON escapes them, in every text and across the agent's words as one
   stream; (b) every part of 4 bytes or more of a value that touches or crosses an edge. The live path keeps its own stream of the
   agent's words (a carry, its edges), as the writer keeps its own.
2. Never a version unredacted first and redacted later: an entry is redacted before it is first sent, and the agent's words a value
   may still continue wait. Only those wait: with no value held nothing waits; otherwise a piece waits only while the stream ends in
   a part of a value of 4 bytes or more, until the next words show it is not one, until any other entry of the agent (so ids still
   increase on the stream: a client may drop an older new id), until its turn ends, Start again, the ring's bound, or at most
   `LIVE_HOLD_MS` (300 ms, checked on the node's 100 ms tick); a piece sent that way has its end treated as an edge.
3. A new follower's snapshot shows the words as they were sent and leaves out those still waiting; the stream brings them.
4. Residuals: those of the file (a value under 8 bytes, a fragment under 4 bytes, the cuts the node cannot see, JSON forms other than
   `serde_json`'s, a secret it does not hold), and these of the live path: the live view and the file may differ where a part of a
   value stands at an edge by chance (each masks it at its own edges); a value's first 3 bytes or fewer can be sent before the next
   words show the value goes on (the rest is replaced; the file, which holds back more, masks them); text sent before a value was
   added to the store stays as sent on streams already open (every later snapshot has it replaced), and a value added is replaced
   from the node's next read of its values (at most a second later); a value over 16 KiB (only one from the node's environment can
   be) can show in part when its words are sent without what follows.
5. The same values are replaced in the agent's own words the node records as hub events (audits of #1157): on an approval card,
   before the request is queued (so the queue, the event and the signature over it hold the same words), an adapter's action, detail
   and always-option label, a helper start's prompt and folder, and a skip card's option and value names; a mesh message's body, a
   task's title, a handoff's summary and refs, and the names, descriptions and hints of the agent's modes, options and commands. Ids
   are kept, and paths in other events (a refused start's or an interrupted agent's folder, a skip card's folder) are not redacted. Not covered: the body of a mesh message an agent sends to an agent on another machine, which the hub relays as written
   (a question for the maintainer: replacing it changes what the other agent is told).

## Amendment B (Accepted 2026-12-13, t-6768): how a conversation is downloaded as Markdown

Status: Accepted 2026-12-13 (the maintainer: "hepsi önerdiğin gibi, 39 ve 47 hariç", [seventh round, item 37](../backlog/decisions.md#decided-waiting-on-the-build), option (a)).
The window makes the download from the redacted pages the node sent. In History and Earlier saved session, Download as Markdown reads the saved pages again. Closing the dialog cancels the download. A failed read or a changed archive produces no file.

**What is already true.**
- `ChatHistory` (CommandRequest 166) and `ChatEarlierHistory` return a conversation's entries newest first in pages of at most 200 entries and
  256 KiB, redacted by the node as the live conversation is (decision 7, Amendment A), and the hub answers them only for an agent the asking
  window may see (`scope.rs`: the owner, and a member whose grant covers the agent). The window already reads and shows exactly those
  entries.
- A frame carries at most 1 MiB (`DEFAULT_MAX_PAYLOAD`). A conversation may hold up to 32 MiB (decision 2, hard cap 256 MiB).
- No user-facing text lives in Rust code or API answers (AGENTS.md). A Markdown file has headings and labels ("You", "Agent", "Tool
  call", "Thinking", "Truncated here").

**(a) The window builds the file from the pages it reads. Accepted.**
1. The conversation's menu gets **Download as Markdown**. The window reads the pages with the commands above (it asks `ChatHistory`, or
   `ChatEarlierHistory` for a terminal agent's earlier conversations as it already does), newest first, until `more` is false or a
   window-side bound is reached: 4 MiB of entry text or 4000 entries, whichever comes first. It then writes the entries oldest first as
   Markdown and saves them with a download the browser makes (a `Blob`; nothing is uploaded).
2. The labels and the line that says the file stops early come from `locales/<lang>/web.ftl` (en and tr), so no text is made in Rust.
   Entry text is data: each line of a tool result is fenced, so a result cannot become a heading or a link of its own.
3. The data that leaves the node is the data the window already holds: the same redaction, the same scope. A member sees nothing more
   than the history shows them. No schema, no capability word, no fixture, no error code, no node change, no hub change. Web only: the
   menu item, the writer, en/tr, vitest (ordering, fencing, the bound, a role's scope), and the screens in both themes.
4. A conversation past the bound says so at its top ("The earliest part of this conversation is not in this file") rather than failing.

**(b) Alternative considered: the node builds the file.** It would need:
- `ChatExport { agent_id = 1; labels = 2 }` as `CommandRequest` field 225 (224 is the highest used), where `labels` carries the window's
  localised headings (the node must not make user-facing text), each at most 64 characters with no control or hidden characters; and
  `ChatExportResult { markdown = 1; truncated = 2 }` as `CommandOk` field 106 (105 is the highest used); capability `chat.export.v1`;
  golden fixtures for the request, the result and a truncated result; the existing `chat.history_unavailable` for a conversation the node cannot build;
- the answer stays under one frame: about 900 KiB of Markdown, so a long conversation always arrives `truncated`, or the command pages as
  `ChatHistory` does (a cursor and more schema);
- the node's redaction reused, the hub's scope as `ChatHistory`'s, and the web's menu item as in (a).
That is three crates and a schema step for a file the window can already write from what it holds, and it still cannot hold a whole 32 MiB
conversation in one answer.

**Decision: (a).** The window builds the file from what the node sent. It uses the history's scope and redaction, needs no schema
change, and keeps labels in the window. The protocol numbers described under alternative (b) are unallocated.

**Build order (a):** one web change (the writer and its tests, the menu item, en/tr, screens in both themes, the Docker
visual run).

