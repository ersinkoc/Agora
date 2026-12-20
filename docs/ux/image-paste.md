# Images to agents in the window (ADR-0199, window step, t-11708)

Status: **Proposed**, design first. It is built after ADR-0199's schema step (agent-24: `agent.attach`, `AgentPrompt.attachment_ids`, the
`[paste]` manifest field in `agent.kinds`) and its node step (agent-258, t-11700: the store, the bounds, the ACP image blocks and the text
fallback). Readers: the leader (agent-224), agent-249 for the typing gate, then the maintainer. It only adds: nothing on screen today moves
or goes (AGENTS.md, 2026-12-19), so the before → now list is the one line in section 8.

The decision is ADR-0199's, accepted on 2026-12-20. **A** for terminal panes: the window uploads the image to the agent's node, and the
node writes a file and answers with its path, which the window types into the pane, quoted. **C** for the chat composer: the image goes
with the message as an ACP image block. This page says how the window does it, and in what words.

## 1. What a person does, and what happens

| Where | The person | The window |
|---|---|---|
| An agent's terminal pane | Ctrl/Cmd+V or Alt+V with an image on the clipboard; or drops an image file on the pane | Uploads it to the agent's machine, then types the file's quoted path at the cursor, through the paste guard, as typing. A short note in the pane: **Image sent to laptop** |
| The chat composer (a conversation) | Pastes, drops, or presses the image button and picks up to 6 | Shows each as a thumbnail with ×. On **Send**, uploads them, then sends the message with their ids. Nothing is uploaded before Send |
| The phone, an agent's screen | Taps **Send an image** in the agent's tool row and picks or takes a photo | In a conversation: adds a thumbnail to the composer. In a terminal: uploads it and types its path |
| The desktop app, a file dropped on another machine's pane | Drops an image file | Step 4b: the shell reads the dropped image (an image only, 8 MiB at most) and the window uploads it. Until then, today's "that pane is on another machine" note stays |

A text paste, a drop of any other file, and a drop on a pane of this machine stay as they are today.

## 2. When the window offers it

- **The machine:** only when the agent's node offers `agent.attach.v1` (the snapshot's capabilities, as `agent.restart.v1` is read today).
  If the node doesn't offer it, the composer has no image button. A paste or drop of an image then says once, in the pane's note line:
  **This agent's machine can't take images yet**. The image is never dropped silently (ADR-0199 decision 4).
- **The kind** (ADR-0199 decision 5, from `agent.kinds`):
  - `path`: the terminal gets the quoted path, with the kind's `image_prefix` before it.
  - `acp`: the composer sends image blocks.
  - `none`, or an unknown kind: the note says **This agent takes no images** and nothing is uploaded.
  - WrongStack stays `none` until a person has seen a typed path attached (the maintainer's answer 4).
- **The chat agent:** when the agent did not advertise `promptCapabilities.image`, the node sends the path as text instead. The window says
  so under the thumbnails, once per message: **This agent reads the images from files on its machine**. This needs the node to say per agent
  whether its ACP session takes images. It is an open item for agent-258's step, and until then the line is left out (section 9, Q1).
- **The person:** a viewer (ADR-0106) has no image button, and a paste does nothing beyond today's. With `signed_commands`, the upload needs
  the typing grant (ADR-0041 Amendment A). An `approval.grant_required` answer holds the upload exactly as a held key is held, in the same
  typing bar, and it goes on when the grant arrives.

## 3. Bounds and words (the node decides; the window refuses early)

Before uploading, the window reads the first bytes, as the node will. It refuses early in the same words the node's stable codes map to,
so a person learns it at once and not after an upload:

| Code | When | en | tr |
|---|---|---|---|
| `attach.type_unsupported` | not PNG, JPEG, GIF or WebP by its leading bytes (an SVG never) | Only PNG, JPEG, GIF and WebP images can be sent. | Yalnızca PNG, JPEG, GIF ve WebP görselleri gönderilebilir. |
| `attach.too_large` (8) | over 8 MiB after shrinking | This image is too big to send (up to 8 MB). | Bu görsel gönderilemeyecek kadar büyük (en çok 8 MB). |
| `attach.too_many` | a 7th image on one message | Up to 6 images per message. | Bir iletide en çok 6 görsel. |
| `attach.too_large` (32) | the agent holds 32 MiB | This agent holds as many images as it can. They are cleared when it ends. | Bu ajan alabileceği kadar görsel tutuyor. Ajan bitince silinir. |
| `attach.unknown` / other | anything else | The image could not be sent. Try again. | Görsel gönderilemedi. Yeniden deneyin. |

- **Shrinking:** a PNG, JPEG or WebP with a longest side over 2048 px is redrawn at 2048 in a canvas, keeping its type (JPEG at quality
  0.9). A GIF is sent as it is, since it may be animated. A redrawn image loses its EXIF; one sent as it is keeps it. So the
  first time a person adds a JPEG, the composer says once (remembered per device): **A photo's location data, if it has any, is sent with it.**
- **Upload:** the window sends 512 KiB chunks in order, with one random 16-byte `attachment_id`. A failed chunk is retried once with the
  same id (the node writes one file per id). Input outranks output: the chunks go one at a time, after a pane's own typing.

## 4. The terminal pane

- `terminal/renderer.ts` today swallows a paste with no text. When the pane is an agent's terminal and the agent qualifies (section 2), a
  paste whose `clipboardData.files` holds an image is handed to the image path instead. A text paste is unchanged.
- **Alt+V** on a focused agent pane reads `navigator.clipboard.read()`. If it holds an image, the image is uploaded as above and the key is
  not sent. If it holds no image (or reading is refused), Alt+V goes to the terminal as today, so a kind's own Alt+V still works where its
  machine has a clipboard.
- **The path** is typed with `quotePath` (file-drop "Quoting, as built"), followed by a space and no Enter, through `r.paste`. The paste
  guard and the typing gate therefore apply as for any paste. The node chooses the name, so it always quotes.
- **The note** under the pane: **Image sent to laptop** (the machine's name), for 4 s. While uploading it says **Sending the image…**, and
  a refusal uses the words of section 3. It reuses the drop note's place and tone (`desktopDrop` `note`), never a toast over the terminal.

## 5. The chat composer (PromptBox)

- **Image button:** a round icon button (`image`) left of Send, the same size as the expand button. Its label is **Add images**, with
  `aria-label` "Add images (up to 6)". It opens a file input (`accept="image/png,image/jpeg,image/gif,image/webp"`, `multiple`).
- **Thumbnails** sit in one row above the textarea, inside the composer's frame:
  - each 56 px square, `object-fit: cover`, `--radius-s`, with a hairline border;
  - a × in its corner (`aria-label` "Remove image 2", "Görseli kaldır: 2"), and the file's name as its title;
  - the row scrolls sideways beyond its width.
  The thumbnail is a small `data:` image drawn in a canvas (the page policy allows `img-src data:`; no `blob:` URL is needed).
- **Paste and drop:** a paste into the textarea with an image adds it, and any text in the same paste is still pasted. A drop on the
  composer adds images. A dropped non-image keeps today's path insert in the desktop app, and anywhere else says the type line from section 3.
- **Send:**
  - The button reads **Sending 2 images…** (busy, not disabled for Stop) while the chunks go. Then `agentPrompt { agentId, text,
    attachmentIds }` is sent.
  - A message with only images and no words is allowed.
  - A refusal from the node keeps the message and its thumbnails in the composer, with the refusal line under them. Nothing is lost.
- **The queue and the conversation:** a sent message shows its images as the same 56 px thumbnails in its bubble, from the window's own
  copy. Another window shows "2 images" in words, since the bytes are not sent back.
- **Keyboard:** each thumbnail's × is in the tab order after the textarea, and Backspace at the textarea's start removes the last
  thumbnail, as chips do.

## 6. Phone

- **A tool button:** the agent's tool row (`phone/Phone.tsx`, beside Clipboard and Preview) gets **Send an image** (icon `image`,
  44 px). It opens the system picker with `accept` as above. There is no `capture` attribute, so the system offers the camera and the
  library both.
- **In a conversation** it adds to the composer. **In a terminal** it uploads and types the path, with the same note.
- The phone shrinks as the window does. A phone has no Alt+V, and paste stays as today's text paste.

## 7. Cost and code

- **Lazy chunk:** all of it (sniffing, shrinking, chunking, thumbnails) is one lazy module, `net/attach.ts`, loaded on the first image
  paste, drop or button press. The window entry gets only the button and the checks: about 1 KB, against about 18.7 KB of gzip headroom
  in the window (757,279 of 776,000 after b5347127d).
- **Off the hot path:** a terminal's paste listener only checks `files.length` before branching, so nothing moves into the PTY read or
  render path. The canvas work happens once per image, on the person's action.
- **Words:** en and tr keys go under `image-*` in `locales/*/web.ftl`.

## 8. Before → now

Nothing is moved or removed. New: the composer's image button, the phone's Send an image, and image paste, Alt+V and drop on an agent's
pane. An image paste on a pane, which did nothing before, now sends the image.

## 9. Open items (for agent-24, agent-258 and the leader)

1. **Per-agent ACP image support:** does the node tell the window whether a chat agent's session took `promptCapabilities.image` (an
   agent snapshot field), or does the node only fall back quietly? Without it, section 2's fallback line is left out.
2. **The path in the answer:** CommandOk `agent_attach { complete, path, name, size }` (agent-258). Is `path` an absolute node path to
   quote with the agent machine's system (Windows or not, from the machine's `os`)?
3. **Grant:** confirm that `agent.attach` counts as typing in `terminal/typingGrant.ts`, beside `terminal.input` and `agent.prompt`.
4. **Desktop drop from another machine (4b):** a Tauri command reading a dropped image file, bounded to 8 MiB and image types only, for
   the desktop owners (mac/WHITE). A separate step.

## 10. Tests and gates

- **Unit:** sniffing by bytes (an SVG and a renamed text file are refused), shrinking keeps type and longest side ≤ 2048, chunking (sizes,
  order, one id), the words for each code, Alt+V falling through without an image, the composer's add, remove, Backspace and the 7th
  refused.
- **e2e** (`scripts/e2e-image-paste.mjs`, a real hub and node with `agora-fake-agent`):
  - a PNG pasted into a terminal pane types a quoted path, and the file exists under the node's attachments folder;
  - with `AGORA_FAKE_ACP_IMAGE=1`, the composer's GIF fixture with "image-check" gets "image-ok";
  - a 7th image and a renamed SVG are refused in words;
  - a viewer gets no button.
- **Also:** `reachable.json` rows for the composer's image button and the phone's Send an image; the Docker visual (the composer at rest
  does not move, since the button appears only with the capability); shots of thumbnails in both themes, at 1440 and 390; axe on the
  composer.
- **Steps, each pushed alone:**
  1. the pane paste and drop;
  2. the composer's thumbnails and Send;
  3. the phone's picker;
  4. the desktop drop from another machine.
