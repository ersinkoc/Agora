# 0199. Pasting images to agents: chat prompts and terminal panes
Status: Proposed
Date: 2026-12-20
Task: t-11671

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

**What each kind takes** (to be measured with the fake agents before the build; what is known now is marked):

| Kind | By path typed in the prompt | By clipboard key | As ACP image content |
|---|---|---|---|
| Claude Code | Reads an image path in the prompt and attaches it (its documented behaviour; **not yet measured here**) | Its paste key reads the machine's clipboard (**not measured**; needs a display) | n/a (its ACP adapter is a separate process, `antigravity`/`claude` ACP rows differ) |
| Codex | `-i/--image <FILE>` is a launch flag (**seen**, codex-cli 0.179.0); a path in the TUI prompt (**not measured**) | Its paste key reads the machine's clipboard (**not measured**) | via `codex` ACP adapters only if they advertise it |
| WrongStack | **unknown**: `wstack --help` (this machine) lists no image option | **unknown** | `wstack acp serve`: needs its `initialize` answer |
| Any ACP agent (`opencode-acp`, `wrongstack-acp`, …) | n/a | n/a | only if `initialize` says `agentCapabilities.promptCapabilities.image` (ACP: an agent must accept text and resource links, images only when it says so) |

So no one design fits every kind, and a kind-by-kind field is needed (decision 5). The measurement is the first build step and may change
the table, not the design.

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
   amendment) so a confined agent can open it. Removed when the agent ends, and at node start for ended agents. The path is returned only to the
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

## Threat model (new rows, to be numbered in the build)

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

## Build order (after the decision)

1. Measure each kind with `agora-fake-agent` and the real tools on a person's machine; fill the table; write the manifest values.
2. Schema (`agent.attach`, `AgentPrompt.attachment_ids`, capability), golden fixtures, `docs/specs/protocol.md`, the threat-model rows. Risky:
   independent review.
3. Node: the store, bounds, cleanup, read set; ACP image blocks and the text fallback.
4. Window: the pane paste and drop, then the composer's thumbnails, then the picker (phone). Each pushed alone, with e2e on the fake agent,
   Docker visual in both themes, `reachable.json` rows and axe.

## Questions for the maintainer

1. **A for terminals and C for chat, on one upload (recommended), or chat only first?** Chat only is smaller and answers the ACP ask, but leaves
   the pane's paste key broken, which is what you reported.
2. **The bounds**: 8 MiB an image, 6 a message, 32 MiB an agent, PNG/JPEG/GIF/WebP only. Larger or fewer?
3. **Images pass the hub in clear**, like typing does. Is that enough, or should they be sealed to the node first?
4. **For a kind we cannot measure** (WrongStack has no documented image input): leave it `none` until its authors say, or ask them?
