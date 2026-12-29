# 0199. Pasting images to agents: chat prompts and terminal panes
Status: Accepted
Date: 2026-12-20
Task: t-11671
Accepted: 2026-12-20, the maintainer answered the four questions below (relayed by agent-224): "1 evet, 2 evet, 3 yeterli, 4 alt+v ile girişi var normalde paste olarak".

Proposed by ersins-macbook-air/agent-24 for the project leader (agent-224), after the maintainer asked on 2026-12-20: pasting an image into an
agent (Ctrl/Cmd+V, Alt+V) does not work in Agora for Claude Code, Codex or WrongStack, on this machine or another, and "we need a way to
paste images here, and ACP chat mode will need image(s) too". Nothing here is built, and nothing here may be built on until the maintainer
has decided. It needs a schema change (a new command and a new field), which per [AGENTS.md](../../AGENTS.md) needs his explicit OK.

It builds on [file-drop](../design/file-drop.md) (option (b) there, "upload to the node, then paste its path", was left unbuilt),
[ADR-0164](0164-a-private-clipboard-across-devices.md) (text only, sealed, between the person's devices), [ADR-0041](0041-signed-routed-commands.md)
(typing is gated), [ADR-0050](0050-windows-agent-confinement.md) (a confined agent reads only its read set) and
[ADR-0090](0090-a-structured-agents-conversation-is-complete.md) (the chat composer; `AgentPrompt` and the queue).

## Context

**Why paste does nothing today.** A terminal agent's TUI gets an image from the *agent machine's* clipboard (its own key) or from a file
path it is given. The window's terminal sends bytes only: a paste of an image gives the page a `ClipboardEvent` with a file and no text,
and `apps/web/src/terminal/clipboard.ts` forwards only text. So the TUI's own key reads a clipboard on a different machine (or none: an
SSH-only server has no display), and nothing else carries the image. The chat composer has no attachment at all: `AgentPrompt` is
`{ agent_id, text }` (`schema/agora/v1/commands.proto:515`), and the ACP bridge sends `"prompt": [{"type": "text", …}]`
(`crates/agora-adapters/src/acp/node.rs:120`).

**What each kind takes** (measured 2026-12-20 on a Mac with the tools installed here, no account, no model call; "not measured" is left where a
real turn is needed, which is build step 1's second half, on a person's machine):

| Kind (version) | Image by path in the prompt | By the tool's clipboard key | As ACP image content |
|---|---|---|---|
| Claude Code (2.1.353) | Not measured. `claude --help` has no image flag; its documented prompt behaviour is to attach an image path it is given. | Not measured (needs a display and a real turn). | Its ACP adapter is a separate process, not installed here. |
| Codex (0.179.0) | A launch flag, **seen**: `codex --image/-i <FILE>...` "image(s) to attach to the initial prompt" (also under `codex exec`). A path typed in the running TUI: not measured. | Not measured. | Not installed here. |
| WrongStack (1.8.17) | **No image option** in `wstack --help` (no image, attach, paste or screenshot line). The TUI's behaviour: not measured, no documentation found. | Not measured. | **Seen: `image: true`** (below). |
| `wstack acp serve` | n/a | n/a | `promptCapabilities {image: true, audio: false, embeddedContext: true}` |
| `opencode acp` (2.4.5) | n/a | n/a | `promptCapabilities {image: true, embeddedContext: true}` |
| `agora-fake-agent` (ACP mode) | n/a | n/a | advertises **no** `promptCapabilities` yet: the build adds a flag to advertise `image` and to report the blocks it got, so the bridge is tested without a real agent. |

How the ACP rows were taken: send `initialize` (`protocolVersion` 1, no client capabilities) to the agent's stdio and read
`result.agentCapabilities.promptCapabilities`; no session and no model were started. **Both real ACP agents here accept images**, so decision 4's
image block is the main path for chat mode, and the text-path fallback only for an agent that says no. For the terminal kinds the two facts
that are firm are that Codex takes image files by path at launch and that WrongStack's TUI documents nothing, so the manifest value for
WrongStack stays `none` until its authors answer (question 4) or a person runs the one real-turn check below on a machine with a login.

The one real-turn check left (one person, once per kind, with a real account; not done here): in the running TUI, type a path to a PNG
in the prompt and send; note whether the model sees it (answers about its content). Do the same with the kind's own paste key for
the clipboard. Record the result in this table.

**What a design must keep.** The hub cannot widen a node's policy ([ADR-0020](0020-approval-authority.md)); typing
into an agent stays gated as typing; the node decides where bytes land, never the hub or the page (file-drop, option (b)); an agent
reads only what its confinement allows; secrets never leave the node; a mesh message never bypasses approvals. Frames are at most 1 MiB
(`crates/agora-protocol/src/frame.rs:30`), and a screenshot is often 1–5 MiB, so an image does not fit a frame.

## Options

**(A) Window sends the bytes to the agent's node; the node writes a per-agent paste file; the window types the quoted path.** One new
node-chosen-folder command (a narrow `files.drop`, as file-drop proposed, not the general writer ADR-0080 keeps off). Works on
every machine, in a browser as well as the desktop app, and for every kind that reads a path. The terminal gets the path as typing.

**(B) The node fills the agent machine's clipboard, then sends the kind's paste key.** Looks like what a person would do, but: an SSH-only
or headless Linux machine has no clipboard or display; it needs clipboard code per OS in `agora-platform` and a different one per
display server; it overwrites what the person copied *on that machine*, and races any other agent doing the same; and the paste key differs
per kind and changes between versions (Alt+V, Ctrl+V, Ctrl+Shift+V), so it breaks silently. **Not recommended.**

**(C) ACP image content on `AgentPrompt`.** The chat composer's attachments go to the node and are sent as `{"type":"image","mimeType","data"}`
blocks in `session/prompt`, for agents that advertise `promptCapabilities.image`. The only way a chat-mode agent can take an image, and the
only one that needs no file on disk. It does nothing for a terminal pane.

## Decision (proposed)

**A for terminal panes and C for the chat composer, on one shared upload, plus a manifest field. B is not built.**

1. **One upload command.** A new `agent.attach` command (capability `agent.attach.v1`): `{ agent_id, attachment_id (16 random bytes, the
   retry key), mime, index, total, bytes }`, chunks of at most 512 KiB so each fits a frame, in order. The node assembles, checks, and
   answers `{ attachment_id, name, bytes }` and **a path only to the typing path** (decision 3); the hub only routes it, as it routes
   `terminal.input`. A device limited to projects (ADR-0115) may send it for its own projects' agents. On a node with a `signed_commands`
   line it needs the same grant as typing (ADR-0041, Amendment A): attaching is a way to make an agent read a file the person chose.
2. **What the node accepts.** Only PNG, JPEG, GIF and WebP, decided by the leading bytes (not the declared mime, not the name); never SVG
   (it carries script and links). At most **8 MiB** an image, **6** images a message, **32 MiB** held per agent; over any bound the command
   answers a stable error (`attach.too_large`, `attach.too_many`, `attach.type_unsupported`), never part of a file. The window shrinks a
   large screenshot first (longest side 2048 px) in the browser, so the usual paste is far below the bound. Metadata (EXIF) is not
   rewritten; the window says once that a photo's location data goes with it (a person's own choice, not ours).
3. **Where it lands.** `<data>/attachments/<agent>/<random>.<ext>` on the agent's node: the node picks the name (a client never gives a path
   or a name), mode `0600`, the folder `0700`, files written to a temp name and renamed, no links followed (the files.rs writer's rules,
   threat model T53). It is outside the worktree, so `git status` stays clean, and it joins the agent's **read set** (an ADR-0050
   amendment) so a confined agent can open it. Removed when the agent ends, and at node start for ended agents; an image a chat agent was
   given as bytes goes sooner, when it answered that turn (t-15494, 2026-12-25; protocol.md, "Images for agents"). The path is returned only to the
   window that sent it and is typed into the pane as quoted text through the existing paste guard (file-drop "Quoting, as built").
4. **The chat composer.** Paste, drop and a picker add images as thumbnails with a × (several per message), uploaded as above on Send (not before:
   an image the person removed is never sent). The prompt then names them: **`AgentPrompt` gains `repeated bytes attachment_ids = 3`** (an
   additive field, ids from decision 1, at most 6). The ACP bridge turns each into an `image` block when the agent advertised
   `promptCapabilities.image`; otherwise the node sends the file's path as text in the prompt (the agent may read it) and the window says so under the
   thumbnail ("this agent reads it from a file"). A node without `agent.attach.v1` leaves the composer's picker out; an image is never
   dropped silently.
5. **A manifest field per kind** (agents are data): `[paste] image = "path" | "acp" | "none"` and, for a kind that needs a prefix, `image_prefix`
   (for example `@`). The window reads it from the node's agent-kinds answer (`agent.kinds`, ADR-0030, `agent.kinds`) and decides what a paste does:
   `path` types the quoted path (with the prefix); `acp` uses decision 4; `none` shows "this agent takes no images" once. The values come
   from the measurement table above, per kind and version; an unknown kind is `none`, never a guess.
6. **Panes.** Ctrl/Cmd+V and Alt+V on a pane whose clipboard holds an image (and no text) upload and type the path at the cursor; a file
   dropped on the pane does the same for an image and keeps today's path paste for any other file on this machine. Text paste is untouched.
   Desktop, web and phone (a picker button in the pane's menu: a phone has no paste key). Nothing is sent until the person pastes or drops.

## Threat model (the rows: T169, and T164 for Amendment A)

- **An attached image is untrusted data.** It may carry text that tells the agent what to do (prompt injection through a screenshot). It goes
  to the agent the person chose, as the person's own input, and can approve nothing: approvals stay signed and verified on the node.
- **A file the node writes on the person's say.** Bounded count and size, type by bytes, node-chosen name and folder, private mode, removed
  with the agent; a retry of one `attachment_id` writes one file; a chunk out of order, a repeated index or a changed total ends the upload.
- **Disk use** is bounded per agent and cleaned; a hub or a plugin cannot send it (a plugin has no such capability, as for the clipboard).
- **The path reaches the pane as typing**, so the paste guard, `signed_commands` grants and the typing indicator all apply.
- **Not private from the hub**: the bytes pass the hub as terminal bytes do (the hub already routes typing). A sealed upload as in ADR-0164 is a
  later option if the maintainer wants images hidden from it.

## Alternatives considered

- **Use `files.write`** (ADR-0080 keeps it off; 512 KiB bound; a whole-machine command a project-limited device cannot sign). Too broad.
- **Put images into the worktree** (visible to every tool, but it lands in `git status`, may race a lease and may be committed by mistake).
- **A clipboard bridge (B).** See above; fragile, and it does nothing on a machine with no display.
- **Base64 text typed into the pane.** Floods the TUI and is read as a paste of text by every kind.

## Built notes

- Schema step: `dd021e2e4`.
- Manifest step (t-11671): `[paste]` (engine 47) with `image` = `path`, `acp` or `none` and `image_prefix`; `AgentKind.paste_image = 17` and
  `paste_image_prefix = 18`; shipped values: Claude Code and Codex `path` (documented behaviour; the real-turn check is still to do), WrongStack
  `none` (until its next release, which takes typed paths, is confirmed), Antigravity `none`, the ACP kinds `acp`.
- WrongStack `path` (t-12335, the maintainer's yes, 2026-12-21): from 1.8.18 it attaches an image whose absolute path stands in the
  submitted line (read from its source by white/agent-167: each path its own token, quoted or bare, an image by name and bytes, at most
  8 paths and 10 MiB a prompt). `e2e-image-paste` I14 reads a fake's submitted line with that rule; a real turn on WHITE is still to do.

## Build order (after the decision)

**One rule for the node step:** `agent.attach` joins `grants::TERMINAL_INPUT` in the SAME commit as the handler that writes files, never after, and the node
offers `agent.attach.v1` only together with that gate (a node that offered it earlier would let a `signed_commands` node take an image without the typing
grant); that commit adds a node test for it.

1. The `initialize` rows are measured (above). Teach `agora-fake-agent` ACP mode to advertise `image`; one person runs the real-turn check per kind; write the manifest values.
2. Schema (`agent.attach`, `AgentPrompt.attachment_ids`, capability), golden fixtures, `docs/specs/protocol.md`, the threat-model rows. Risky:
   independent review.
3. Node: the store, bounds, cleanup, read set; ACP image blocks and the text fallback.
4. Window: the pane paste and drop, then the composer's thumbnails, then the picker (phone). Each pushed alone, with e2e on the fake agent,
   Docker visual in both themes, `reachable.json` rows and axe.

## The maintainer's answers (2026-12-20)

1. **A for terminals and C for chat, on one upload: yes.**
2. **The bounds: yes** (8 MiB an image, 6 a message, 32 MiB an agent; PNG, JPEG, GIF, WebP).
3. **Images pass the hub in clear, like typing: enough.**
4. **WrongStack takes an image by its own clipboard paste key, Alt+V** ("alt+v ile girişi var normalde paste olarak"). Decision 5's manifest records that
   native way (`clipboard`, key `alt+v`) for the kind, but Agora fills no clipboard (B is out), so for WrongStack Agora uses A too: the
   path is typed into the prompt, and WrongStack is asked to attach an image whose path is typed or pasted there (the project leader adds it
   to the WrongStack expectations). A later attach through the host protocol (ADR-0190) stays an option. Until WrongStack does, its manifest value
   is `path` only once a person has seen a typed path attached; until then it is `none`.

**The schema is approved by these answers:** the `agent.attach` command with its chunks (capability `agent.attach.v1`), `AgentPrompt.attachment_ids = 3`,
and the `[paste]` manifest field. The exact numbers, checked free on `main` (083b32aca) right before the schema step: `CommandRequest.agent_attach = 238`, `CommandOk.agent_attach = 114`,
`AgentPrompt.attachment_ids = 3`, messages `AgentAttach` and `AgentAttachResult` in `schema/agora/v1/attach.proto`, error codes `attach.too_large`,
`attach.too_many`, `attach.type_unsupported` and `attach.unknown`. Frame limit: a chunk is at most 512 KiB (decision 1; a protocol constant, a smaller chunk is allowed, no negotiation; 16 chunks make exactly the 8 MiB bound).
The answer always carries `path` to the window that sent the chunk (a terminal pane types it, the chat composer ignores it); it never goes to another client
(the hub step routes the result to the asker only). A fault in an upload is `protocol.invalid_message` and a missing agent `agent.not_found`; the new
codes are only for the byte and image bounds, the type, and an unknown image id in a prompt. The node step adds `agent.attach` to `grants::TERMINAL_INPUT`.

## Amendment A: a chat entry names the images sent with it (t-11708 follow-up, 2026-12-20)

Status: Accepted. The maintainer, 2026-12-20, answering his morning queue ("önerilerine evet", relayed by agent-224): "Bubble thumbnails for
sent images (a small schema field on the chat entry): yes, schema approved". What follows is agent-272's design under that yes (the field's
shape, the new message, the rules below); agent-249 reads the schema step.

**The gap.** The composer sends images with a message (decision 4), but the node's `ChatEntry` for the person's prompt holds its text only, so
the person's bubble shows no thumbnails and another window cannot say that images went with it.

**The change (additive; nothing published changes; no new capability).**

1. `ChatEntry` gains `repeated ChatAttachment attachments = 22`: on a `CHAT_ROLE_USER` text entry (and its queued form), the images the node
   sent with that prompt, in the prompt's order, at most 6 (decision 2). A new `message ChatAttachment { bytes attachment_id = 1; string mime = 2;
   uint64 size = 3; }`: the 16-byte id the window uploaded it under (decision 1: random bytes the window made as the upload's retry key, never
   a hash of the content, so it confirms nothing about a file anywhere else), the type the node decided by the leading bytes (`image/png`,
   `image/jpeg`, `image/gif`, `image/webp`; never the declared mime), and its size in bytes. No path and no file name: those stay with the
   window that uploaded the image (decision 3).
2. **No capability.** A window draws what an entry carries; an older node fills nothing, and the bubble is the text alone, as today. An older
   window and the TUI ignore field 22. A person's message still needs words (the composer's Send waits for them, as today), so no entry with
   attachments has empty text and no client ever draws an empty bubble because of this. Sending images without words is left for later
   (follow-ups.md, "A chat message's images are not shown"); it would need a capability, since older clients draw an empty user entry.
3. **What a window draws.** The window that uploaded an image keeps its own small copy (a thumbnail, in memory, for that session only) keyed by
   the id, and draws it in the bubble. Any other window, and the same window after a reload, draws a quiet placeholder per image with its type
   and size ("PNG image · 240 KB"): the bytes never go to other windows by this amendment. A later step may let a window ask the node for a
   thumbnail; that is a new command and its own decision.
4. **Kept history.** The node fills the field only from the images of a prompt that was given to the agent (`AgentPrompt.attachment_ids`,
   resolved and consumed for good): the person's entry goes into the conversation before the agent is called (so the answer never comes ahead of
   it) without attachments, and the node replaces it in place (same entry id, ADR-0090; a client without `chat.rich` keeps the first version,
   so it shows no images) with them once the call succeeded or the agent may hold
   the prompt (`NoAnswer` with `given`); a queued prompt's entry gets them when it is sent. A prompt that failed and was taken back never named
   its ids in the conversation, and the node releases them so the window can retry with them. The node keeps the field with the entry wherever it
   keeps the entry (the ring and the transcript file), so a restart and a later subscriber see the same list. The entry never depends on the
   image file: the node removes the files when the agent ends (decision 3), and a bubble drawn from the entry (the placeholder) is the same before and after; the uploading window's copy lives only in
   its memory.
5. **Bounds** (an entry is untrusted data). The hub relays a conversation's frames without decoding them and keeps none (ADR-0038; nothing in
   `crates/agora-hub/src` names `ChatEntry`, `ChatSnapshot` or `ChatHistoryResult`), so there is no hub step. The node, reading its transcript
   file back (`seeded_entry`), keeps at most 6 attachments of a user text entry, each with a 16-byte id and one of the four types, and drops the
   rest and any on another kind of entry. A window applies the same rule before it draws and never shows `mime` as anything but one of its
   own four words.

**Threat model.** The ids now reach every window that may read the agent's conversation, viewers included. A viewer cannot use one: naming an
id in a prompt (`AgentPrompt.attachment_ids`) needs the right to prompt that agent (protocol.md, "Images for agents"), and a later command that
reads an image by id must keep that rule. Today no command reads an image by id, so an id lets nobody see an image. An id appears in the
conversation only after its prompt was given (item 4), when the node has consumed it for good: naming it again is `attach.unknown`. `mime`
comes from the node's sniffing and `size` from the bytes the node stored (never the window's declared size); neither is text a model wrote. New
row in the build: "an attachment id seen in a conversation reads nothing and names nothing a prompt can send again".

**Built.** Schema step `8f62956d4`. Node step: `submit_to_adapter_inner` sets them on the entry after the call is given (`ChatBoard::attach`,
in place) or with a queued prompt (`push_queued_with`); `transcript.rs` writes them (`"attachments": [{"id": hex, "mime", "size"}]`) and
`seeded_entry` bounds them on reading back (`attachments::TYPES`, held to what the sniffer decides by a test); threat model T164.
Other windows see them as soon as the adapter has taken the prompt, not at the end of the turn: the ACP bridge answers `session/prompt` once it
has passed the prompt on, and the node waits for any adapter at most its 10 s (a prompt given without an answer names them then); the
sender's own window can draw its copies at once. Window step: the bubble draws them (`docs/ux/image-paste.md` section 5a): the sending window's
own thumbnails by upload id (`net/sentImages.ts`, memory only), a tile with the type and size anywhere else; `chatLine` holds an entry to the
same bounds as the node.

**Build order.** (1) Schema: `ChatEntry.attachments = 22`, `ChatAttachment`, golden fixtures (the generated one, a named entry with
attachments, and a check that the published `ChatEntry` fixture re-encodes byte-identical), `docs/specs/protocol.md`; agent-249 reads it.
(2) Node: fill the field as item 4 says (a test that a failed prompt's entry, if kept, names no ids and that the retry carries them), keep it in
the transcript file and bound it on reading (a test for each bound of item 5), the threat-model row, a node test with the fake ACP agent.
(3) Window: the bubble's thumbnails from the composer's copies and the placeholder elsewhere (words in `locales/`); e2e on the fake agent, Docker visual in both themes, `reachable.json`.

## Amendment B: a chat message of images with no words (accepted, 2026-12-20)

Status: Accepted. The maintainer, 2026-12-20, about 18:45, relayed by agent-224: "1 evet", yes to the question below, schema included: a
person's chat message may be images with no words, behind the node capability `chat.images_only.v1`; the meaning of `AgentPrompt.text`
(and of a person's `ChatEntry.text`) widens only under it; an older window shows such a message as an empty one until it is updated.
Designed by agent-272 (from the follow-up "A chat message of images with no words cannot be sent", agent-224's card after 0.3.89); built in
the order below, agent-249 reading each step.

**The gap.** A person who pastes a screenshot and has nothing to add cannot send it: the composer's Send waits for words (Amendment A, item 2).
The person types a word they did not need ("see", ".") so that the agent gets the image.

**What is in the way today (read on `88fb05eca`).**

1. *The node takes it already.* `AgentPrompt` with `attachment_ids` and empty `text` passes the node's prompt path
   (`control/execute/images.rs`: nothing refuses empty text) and the person's entry is a `CHAT_ROLE_USER` text entry with empty `text`
   (`ChatBoard::push_user`), later replaced with its `attachments` (Amendment A, item 4). The ACP bridge always sends a text block first
   (`acp/node.rs`: `{"type":"text","text":""}`, then the image blocks).
2. *A published promise says it never happens.* `ChatEntry.attachments` (22) says "The text is never empty because of it (a prompt with images
   still has words)"; `AgentPrompt.attachment_ids` (3) says the images are "sent with the text". A client may rely on that.
3. *Out-of-date clients draw it as an empty message.* An older web window draws a user entry with empty text as an empty bubble with a Copy
   that copies nothing (`UserText`); the TUI draws "You:" and nothing. An unknown `ChatKind` is no way out: the web maps it to `text`
   (`KINDS[e.kind] ?? 'text'`) and the TUI to its plain text, so a new kind is the same empty message there and costs an enum value.
4. *Nobody between can filter it.* The hub relays a conversation's frames without decoding them (ADR-0038), so it cannot hold such an entry
   back from a window that would draw it empty; the node does not know which clients read a conversation.

**The change.**

1. **A capability, offered by the node: `chat.images_only.v1`.** "This node takes an `AgentPrompt` with images and no text, and its person's
   entry for it has empty `text` and its `attachments`." A window lets Send go with one image or more and no words only for an agent whose node
   offers it (and `agent.attach.v1`); for any other agent Send waits for words, as today. Published to windows like the other node
   capabilities (`agora-protocol::handshake`, the hub's list).
2. **The promise changes, the shape does not.** No new field, no new message. The comments on `ChatEntry.attachments` and
   `AgentPrompt.attachment_ids` say: with `chat.images_only.v1`, a person's text entry may have empty `text` when it carries `attachments`
   (and only then); a prompt may name images with no text. `docs/specs/protocol.md` the same. This is the schema question below.
3. **The node.** Refuses an `AgentPrompt` with empty text and no images as `invalid` (today nothing in the prompt path refuses one; the
   composer never sends one). For a chat agent the ACP bridge leaves the text block out when the text is empty, so the agent gets the image blocks
   alone (ACP's `prompt` is a list of content blocks, and an image block is one); an agent without `promptCapabilities.image` gets the quoted
   paths as its text (decision 4, unchanged). A terminal agent gets the quoted paths typed, as a pane paste does. The bounds are decision 2's.
4. **The window.** Send is enabled by an image alone on such a node. The bubble draws the images and no empty line of words under them, and no
   Copy (there are no words to copy); the queued form the same. Other windows draw the tiles of Amendment A, item 3.
5. **The TUI** (same release): a person's entry with no words and `attachments` reads "You: 2 images (PNG · 240 KB, JPEG · 1.1 MB)" from
   `locales/`, so the TUI that ships with the node never shows an empty line.

**What an out-of-date client shows.** A web window is served by the hub, so after the update and a reload it is the new one; the desktop app
says "Agora was updated. Reload to continue." Until then (a tab left open across the update, an older TUI or desktop app talking to a newer node), such a
message is an empty bubble or "You:" with nothing. Nothing is lost: the agent got the images, and its answer follows. We take that, since no
part of the path can hide the entry from an older client (item 4 above).

**Alternatives considered.**

- *The node puts a marker in `text`* (an image symbol, so an older client shows something). Rejected: it is user-facing text made in Rust, it
  would reach the agent as words the person did not type unless the entry and the prompt diverge, and a newer client would need a new field to
  know the text is not the person's.
- *A new `ChatKind` for an images-only message.* Rejected: older clients draw an unknown kind as text, so it fixes nothing for them (item 3).
- *The window sends a word for the person* (a translated "image"). Rejected: the agent would read words the person did not write.
- *Keep it as it is.* The cost is a typed filler word per screenshot.

**Threat model.** Nothing new: the same command, grant, bounds and untrusted-image rows as decision 2 and Amendment A. An empty prompt with no
images is refused rather than typed (a small tightening).

**Measurement the build owes.** Whether each ACP agent kind takes a prompt of image blocks only can be measured only in a session; this machine
starts no real agent session, so the build tests it with `agora-fake-agent` (a flag that reports the blocks it got) and records per kind, from
the agents' own documentation or a person's run, whether an image-only prompt is taken. A kind that refuses one answers with the agent's
error, which the node already shows as a notice (`adapter.turn_failed`); the images were given and consumed (decision 1), so the person pastes
them again with words.

**Question for the maintainer.** May a person's chat message be images with no words, with the node capability `chat.images_only.v1` and the
changed promise on `ChatEntry.attachments` and `AgentPrompt.attachment_ids` (no new field), knowing that an out-of-date window or TUI shows
such a message as an empty one until it is updated? Recommendation: **yes**.

**Build order (if yes).** (1) Protocol: the capability constant, the two comments, `docs/specs/protocol.md`, the hub's capability list and
its test; agent-249 reads it. (2) Node: the empty-prompt refusal, the bridge's text block left out when empty, the fake agent's report flag
and a node test of an image-only prompt end to end, the capability offered. (3) Window and TUI: Send on an image alone, the bubble without the
empty line and Copy, the TUI's line (en and tr), e2e-image-paste on the fake agent, Docker visual in both themes, a `reachable.json` row.

**Built.** Step 1, protocol (2bdd21e1a, agent-249 read it): the capability, the two comments, and the hub requiring both
`agent.attach.v1` and `chat.images_only.v1` for a prompt of images alone, each refused as `protocol.capability_missing` naming the one
missing. Step 2, node (agent-249 read it): the node offers the capability; a prompt with neither text nor images is
`protocol.invalid_message` (`field` `text`; empty means no bytes, as at the hub, so a prompt of spaces is still words); the ACP bridge
sends the image blocks alone when the text is empty, and refuses a prompt that would have no block at all (`adapter.image_unavailable`);
`agora-fake-agent --acp` with `AGORA_FAKE_ACP_IMAGE` says `images-only:N` for such a prompt. The per-kind record of real agents taking image-only prompts is owed by a person's run (follow-ups). Step 3, the window and the terminal client: Send goes with
an image alone for an agent whose machine offers both capabilities (`ComposerImages.wordless`); such a bubble is its images only, with
no Copy, waiting or not; a saved conversation says "2 images sent with this message"; the TUI says "You: 2 images (PNG · 240 KB, …)"
(`tui-chat-images`).

## Amendment C: a window asks the agent's machine for a picture of the conversation (accepted, 2026-12-29)

Status: Accepted 2026-12-29 (the maintainer chose it in the project leader's dialog, about 21:13, as recommended; relayed by agent-305), with its
schema. The maintainer was told the recommended answers to the three questions below about 21:17 (viewers see the pictures;
up to 30 days with the two limits; the schema) and made no objection. Designed by aero/agent-5 (t-16000), proposed 2026-12-27. Not built yet.

**The gap.** Only the browser that sent an image can show it. The same person's phone, another browser and another member who follows the
conversation see a tile with a size. A picture the agent itself gives (a screenshot from a tool step) is shown nowhere.

**The change.**

1. **One read command.** `AgentImageRead { agent_id, attachment_id, index }`, answered with `{ mime, size, total, data }`, pieces of at most
   512 KiB as in `AgentAttach`. Capability `chat.image_read.v1`, offered by the node. The hub routes it and keeps nothing; the answer goes only
   to the asker. An id the machine does not hold, or no longer holds, is `attach.unknown`, and so is one of another agent. No path is ever
   given back. The numbers are chosen, and checked free on `main`, right before the schema step.
2. **Who may ask.** Whoever may read that agent's conversation, checked at the hub and on the node at each request, as for the conversation
   itself. *This changes a rule of Amendment A*, whose threat model says that a later read by id must need the right to prompt the agent. See
   question 1.
3. **What the machine keeps.** Today an image's file goes when the agent answered or ended, so the node must keep a copy for reading:
   `<data>/chat-images/<agent>/<id>`, apart from the agent's own 32 MiB, private to the account, never in the agent's read set. Bounds: 64 MiB
   an agent, 512 MiB a machine, 30 days; the oldest go first. It goes with the agent when that is removed from the list. A window draws the
   tile again for one that is gone.
4. **The agent's own pictures.** Only bytes that the agent's adapter handed over in the protocol (an ACP `image` block in a reply or a tool
   result). The node decides the type by the leading bytes, keeps the image under an id of its own and names it in `ChatEntry.attachments` of
   that entry, at most 6 an entry and 8 MiB each. **A path or an address that an agent writes in its words is never opened or fetched**: that
   would let a page the agent read choose a file of the machine to show in a window. The field's published comment says "a person's text
   entry" today; its meaning widens only under the new capability, as in Amendment B. An older window drops the field on any other entry, so
   it shows the words as today. A reply of a picture alone has empty words there, which Amendment B accepted for a person's message.
5. **Types.** PNG, JPEG, GIF and WebP by their bytes. SVG never. The window draws them only as an `<img>` from a `data:` address, so the page's
   policy stays as it is.
6. **When a window asks.** Only for a picture in view, one at a time, after input and the conversation's own frames. Up to 512 KiB (one
   piece) by itself; a larger one stays a tile until a press, so a phone does not load 8 MiB unasked. A picture this browser sent itself comes
   from its own copy and is not asked for.

**Threat model (to add with the build).** A viewer sees pictures of a conversation it may read (question 1). An id guessed or taken from
another agent's conversation reads nothing: 16 random bytes, looked up under the named agent only. A model's picture is untrusted data: type
by bytes, bounds before writing, never a path. A window that asks without end is held by the hub's command rate and one open read a
connection. The pictures pass the hub in clear, as typing and uploads do (the maintainer's answer 3, 2026-12-20). A person's screenshot now
stays on the agent's machine up to 30 days, where today it goes with the answer or the agent.

**Alternatives.**

- *The hub keeps them:* every machine's screenshots in one place; the hub keeps no conversation today (ADR-0038).
- *The pictures inside the conversation's frames:* every reader would load every picture, on every open.
- *The node makes small copies:* needs an image decoder on the node, a new dependency that reads untrusted bytes.
- *`files.read` on the kept file:* gives a window a path, and a right to files that a viewer must not have.

**Not measured yet.** Which ACP kinds hand over image blocks in a reply or a tool result, and how large they are. That needs a person's real
sessions; without it, build items 1 to 3 first and item 4 after.

**Questions for the maintainer.**

1. May everyone who may read a conversation, viewers included, see its pictures? *Recommended: yes.* The words about the picture are already
   theirs to read. The other answer, only those who may write to the agent, keeps Amendment A's rule.
2. May the agent's machine keep the pictures up to 30 days (64 MiB an agent, 512 MiB a machine)? *Recommended: yes.*
3. Schema: one command, one answer and one capability, and the wider meaning of `ChatEntry.attachments`. Yes?
