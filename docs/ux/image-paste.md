# Images to agents in the window (ADR-0199, window step, t-11708)

Status: the design owner's (ADR-0024 Amendment C); step 1 (the pane) is built, the rest is not. It is built after ADR-0199's schema step (agent-24: `agent.attach`, `AgentPrompt.attachment_ids`, the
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
| The chat composer (a conversation) | Pastes, drops, or chooses **Add images** in the **+** menu and picks up to 6 | Shows each as a thumbnail with ×. On **Send**, uploads them, then sends the message with their ids. Nothing is uploaded before Send |
| The phone, an agent's screen | Taps **Send an image** in the agent's tool row and picks or takes a photo | In a conversation: adds a thumbnail to the composer. In a terminal: uploads it and types its path |
| The desktop app, a file dropped on another machine's pane | Drops an image file | Step 4b: the shell reads the dropped image (an image only, 8 MiB at most) and the window uploads it. Until then, today's "that pane is on another machine" note stays |

A text paste, a drop of any other file, and a drop on a pane of this machine stay as they are today.

## 2. When the window offers it

- **The machine:** only when the agent's node offers `agent.attach.v1` (the snapshot's capabilities, as `agent.restart.v1` is read today).
  If the node doesn't offer it, the **+** menu has no **Add images**. A paste or drop of an image then says once, in the pane's note line:
  **This agent's machine can't take images yet**. The image is never dropped silently (ADR-0199 decision 4).
- **The kind** (ADR-0199 decision 5): the agent's own kind's `paste_image` and `paste_image_prefix` in its machine's `agent.kinds`
  answer, read once per machine that offers `agent.attach.v1` (`net/pasteKinds.ts`), read again when the machine is back after going
  away, and after a failed read at most once a minute. The rules are agent-24's, from agent-249's read (2026-12-20):
  - `path`: the terminal gets the quoted path. The kind's prefix goes before it only when it is 1 to 8 of `A-Z a-z 0-9 @ # / . _ -`.
    Any other prefix (`;reboot;`, a backtick, `$HOME`, `a|b`, a space) is dropped, and the path is still typed.
  - `acp`: the composer sends image blocks. Its terminal, if it has one, takes no path.
  - `none`, an empty value, or a kind the machine doesn't list: the note says **This agent takes no images**, and nothing is uploaded.
    Empty is never read as `path`.
  - As shipped: Claude Code, Codex and WrongStack `path` (WrongStack from 1.8.18, which attaches a typed path at Enter, t-12335),
    Antigravity `none`, the ACP kinds `acp`, no prefix yet. An older WrongStack leaves the path as text. WrongStack takes at most
    8 paths and 10 MiB of images a prompt: a ninth image, or the second of two large ones (8 MiB each), stays as text. The pane's
    "images sent" note counts what reached the machine, not what WrongStack attached.
- **A Shell never** takes a path, whatever its manifest or the hub says, and nor does a Shell with an agent running inside it: a typed
  path there would be a command line. Its paste stays today's (a paste with no text does nothing), and there is no note, since a Shell
  is not an agent's terminal. Until a machine's kinds are read (a moment after it connects), its panes also stay as today, without a
  note.
- **The chat agent:** when the agent did not advertise `promptCapabilities.image`, the node sends the path as text instead. That is
  internal to the node and its adapter: the agreed schema gives the window no per-session field (agent-258), so the window promises nothing
  per session and says no fallback line.
- **The person:** a viewer (ADR-0106) has no image button, and a paste does nothing beyond today's. With `signed_commands`, the upload needs
  a grant (ADR-0041 Amendment A). The node gates `agent.attach` as `agent.prompt` is gated for the same agent (agent-258, agent-249): for a
  terminal agent it is typing, so the window's typing grants cover it (`net/grant.ts` maps `agentAttach` to `agent.attach`, and a refusal
  naming it takes the typing path: Allow typing). An `approval.grant_required` answer holds the upload exactly as a held key is held, in
  the same typing bar, and it goes on when the grant arrives. For a chat agent it follows the composer's own prompt policy, so the
  composer's refusal stays the plain "not allowed here" with the node's stable code.

## 3. Bounds and words (the node decides; the window refuses early)

Before uploading, the window reads the first bytes, as the node will. It refuses early in the same words the node's stable codes map to,
so a person learns it at once and not after an upload:

| Code | When | en | tr |
|---|---|---|---|
| `attach.type_unsupported` | not PNG, JPEG, GIF or WebP by its leading bytes (an SVG never) | Only PNG, JPEG, GIF and WebP images can be sent. | Yalnızca PNG, JPEG, GIF ve WebP görselleri gönderilebilir. |
| `attach.too_large` (8) | over 8 MiB after shrinking | This image is too big to send (up to 8 MB). | Bu görsel gönderilemeyecek kadar büyük (en çok 8 MB). |
| `attach.too_many` | a 7th image on one message | Up to 6 images per message. | Bir iletide en çok 6 görsel. |
| `attach.too_many` (16) | 16 uploads in progress | This agent has 16 image uploads in progress. Wait for one to finish and try again. | Bu ajana aynı anda 16 görsel yükleniyor. Birinin bitmesini bekleyip yeniden deneyin. |
| `attach.too_many` (64) | 64 images held | This agent already has 64 images. Start another agent to send more. | Bu ajanda 64 görsel var. Daha fazlasını göndermek için başka bir ajan başlatın. |
| `attach.too_large` (32) | the agent holds 32 MiB | This agent's images would be over 32 MB in total. Send a smaller one, or use another agent. They are cleared when this one ends. | Bu ajanın görselleri toplam 32 MB sınırını aşar. Daha küçük bir görsel gönderin ya da başka bir ajan kullanın. Bu ajan bitince görselleri silinir. |
| `attach.unknown` / other | anything else | The image could not be sent. Try again. | Görsel gönderilemedi. Yeniden deneyin. |

Several files added at once, more than one left out (t-13750): the line says how many and which, three names at most ("3 files were
left out: notes.txt, big.png, b.pdf."; more: "… and 2 more"), then each reason above once. One file left out keeps its own line.

- **Shrinking:** a PNG, JPEG or WebP with a longest side over 2048 px is redrawn at 2048 in a canvas, keeping its type (JPEG at quality
  0.9). A GIF is sent as it is, since it may be animated.
- **What a photo says besides its pixels never goes** (`net/imageMeta.ts`). A PNG, JPEG or WebP is sent without its EXIF, XMP, IPTC,
  comments and thumbnails: where and when it was taken, on what camera, and a thumbnail that can show what a crop removed. The bytes are
  cut, not redrawn, so the pixels go byte for byte:
  - JPEG: JFIF stays without its thumbnail, an ICC profile and Adobe's colour segment stay; every other APPn segment and comment goes,
    also between the scans of a progressive JPEG, and so does anything after the image's end (a phone's motion-photo video, the other
    pictures of a multi-picture file);
  - PNG: only the chunks it needs to show stay (the image, colour, transparency, pixel density, an animated PNG's frames, and an unknown
    critical chunk); text, time, `eXIf` and private chunks go, and anything after `IEND`;
  - WebP: `EXIF`, `XMP ` and unknown chunks go, and its header's flags say so;
  - the orientation alone is kept, as a one-entry EXIF (an `eXIf` chunk in a PNG), so a phone photo still shows upright; none when it
    is upright already. A WebP keeps none: browsers show a WebP as stored, so only a viewer that honours its EXIF would turn it;
  - a kept ICC colour profile may name the device or program that made it (never a place);
  - an image whose metadata cannot be read is redrawn at its own size, which keeps none; one that cannot be redrawn either is refused
    (**The image could not be sent. Try again.**). It never goes with its metadata.

  A GIF is sent as it is: it carries no camera data, though its comments and XMP, if any, go with it.
- **Upload:** the window sends 512 KiB chunks in order, with one random 16-byte `attachment_id`. A failed chunk is retried once with the
  same id (the node writes one file per id). Input outranks output: the chunks go one at a time, after a pane's own typing.

## 4. The terminal pane

- `terminal/renderer.ts` today swallows a paste with no text. When the pane is an agent's terminal and the agent qualifies (section 2), a
  paste whose `clipboardData.files` holds an image is handed to the image path instead. A text paste is unchanged.
- **A drop:**
  - In a browser, the page gets the dropped files themselves, and an agent pane that takes images sends them.
  - The desktop app hands the page paths, not files. A drop on a pane of this machine keeps today's path paste. On a pane of another
    machine whose agent takes images, the page asks the shell for each dropped file's bytes by the drop's id
    (`read_dropped_image { dropId, index }`, t-11721, agent-12), and the shell hands over only a regular file of its latest drop, of at
    most 8 MiB, that starts as an image does.
  - With nothing image-like in the drop, or more than 6 files, the pane keeps today's "another machine" note.
- **Alt+V** (step 4, as built; `altImageKey` and `clipboardImages` in `terminal/keys.ts`, `onKey` in `terminal/renderer.ts`). Some agents
  paste an image by their own key, Alt+V. In a pane that takes images, on Windows and Linux, Alt+V reads the clipboard
  (`navigator.clipboard.read()`; the browser may ask the first time):
  - images and no plain text there: they go as a pasted image does (the same upload, note and typed path);
  - anything else (text, nothing, a read the browser refuses or a webview without the call): the program gets Alt+V itself, `ESC v`,
    exactly what the terminal sent before, once the clipboard has answered. A key typed during that wait may reach the program first;
  - the wait is at most 2 s (`ALT_IMAGE_WAIT_MS`): a browser's first-use question or a "Paste" callout that is not answered by then gives
    the program `ESC v`, and its later answer is dropped, so the first Alt+V after such a question may go as the key and the next one
    works;
  - only the first press counts (a held key's repeats are the terminal's own), and only while the terminal itself has the focus, since it
    reads the person's clipboard;
  - a pane that takes no images (a Shell, an agent of another kind, a machine without `agent.attach.v1`), Shift+Alt+V, AltGr (Ctrl+Alt,
    a typing key on many layouts) and any other key are left to the terminal as before, and the clipboard is not read. A page served over
    plain HTTP has no clipboard call, so Alt+V is unchanged there;
  - in the Linux desktop app, whose webview refuses the read, the app reads the image itself
    ([ADR-0204](../adr/0204-pasting-from-the-menu-in-the-linux-app.md), `net/desktopClipboard.ts`): one PNG of at most 8 MiB, only when no
    plain text is beside it. One that is too large is said as a dropped one is. Paste in the menu brings no image there;
  - tested in Chromium (e2e I9); Firefox, Safari and the other webviews are untested for the read, and fall back to `ESC v` when
    it is missing or refused.

  On a Mac, Option+V types a character (Option is not Meta in the window), so it is left alone there; Command+V pastes an image.
- **The typing OK:** when the machine wants the owner's OK to type into the agent (`approval.grant_required`), the usual question opens.
  The image waits for up to 2 minutes for the OK, then goes once (as held keys do). A change of grants that gives none (another agent's,
  an end) leaves it waiting within the same 2 minutes. The note meanwhile says **Allow typing into this agent, and the image goes. After two minutes, paste it again.**
- **Before reading a file** the window looks at its first bytes and its size. A file that is no image, one over 64 MiB (a video, never
  a photo that may still shrink under 8 MiB), or a PNG, JPEG or WebP of more than 100 million pixels is refused without being read or
  decoded. The size is read from the header (a PNG's IHDR, a JPEG's frame header, a WebP's first chunk) in the first 1 MiB; a JPEG
  whose frame header lies further on (many large segments before it) is looked at whole, as read for sending (at most 64 MiB), before
  anything is decoded. A JPEG or WebP whose header does not say its size is refused as **The image could not be sent. Try again.**
  (such a file is broken), never decoded to find out.
- **Location data:** never sent: see section 3.
- **The path** is typed with `quotePath` (file-drop "Quoting, as built"), followed by a space and no Enter, through `r.paste`. The paste
  guard and the typing gate therefore apply as for any paste. The node chooses the name, so it always quotes.
- **The note** under the pane: **Image sent to laptop** (the machine's name), for 4 s. While uploading it says **Sending the image…**, and
  a refusal uses the words of section 3. It reuses the drop note's place and tone (`desktopDrop` `note`), never a toast over the terminal.

## 5. The chat composer (PromptBox)

As built (step 2b). Offered for a chat agent (no terminal) whose machine offers `agent.attach.v1` and whose own kind says `acp`
(`composerImagesFor` in `terminal/paneImages.ts`, beside the panes' rule). A path kind's images go through its terminal pane (section 4);
a Shell, a closed agent and a viewer's window get no button. A window never sets `attachmentIds` for a machine without the capability.

- **Image button:** an icon button (`image`) in the composer's tool row right after Expand, the same size, named **Add images** with
  `aria-label` "Add images (up to 6)". It opens a file input (`accept="image/png,image/jpeg,image/gif,image/webp"`, `multiple`).
- **Thumbnails** sit in one row above the text box, inside the composer's frame:
  - each a 56 px square, `object-fit: cover`, `--radius-s`, with a hairline border, drawn small in a canvas as a `data:` image (the
    page policy allows `img-src data:`). An image the browser cannot draw (a GIF's bare signature, say) shows its name with an image icon
    instead; it is still sent;
  - a round remove button on its top corner ("Remove image 2", "Görseli kaldır: 2"), a finger wide on a touch screen; the file's name is
    the square's title;
  - the row scrolls sideways beyond its width.
- **Adding:** each image is checked and shrunk as in section 3 the moment it is added (the code is loaded with the first image). A refused
  file says why under the box (the words of section 3); the others are still added. At most 6 wait at once.
- **Paste and drop:** a paste into the text box with an image adds it, and any text in the same paste is still pasted. Files dropped on
  the composer in a browser are added. Inside the desktop app a drop is the app's own (`net/desktopDrop.ts`): on a chat of this
  machine it still puts the files' paths in the box, as before. On a chat of another machine whose composer takes images, the app hands
  over each dropped image's bytes (`read_dropped_image`, as for a pane, section 4) and they wait with the others; a dropped file that is
  no image, or too large, is said in the same words, and the others are still added. A composer that takes no images keeps today's
  "another machine" note, and so does a drop of more than 6 files.
- **Send:** images go with words. Send stays off while there are images and no text, and the line under the box says **Add a message to
  send with the images.** (an images-only message would show as an empty bubble: the node records the text alone). Send is not ready
  either while an added file is still being read and shrunk, and the line says **Reading…** (t-17782): no message leaves without an image
  added before it. A file not read after 30 seconds is left out for good, with why. Whoever leaves the chat meanwhile finds the words
  there again, and that an image is missing. At Send:
  - the line reads **Sending 2 images…**; each image is uploaded to the agent shown at Send, then `agentPrompt { agentId, text,
    attachmentIds }` is sent. Images added while it goes wait for the next message;
  - a refusal of the message keeps the text and the images; sending again uses the same ids (the node takes them back when the message did
    not reach the agent), and once more uploads them when the node no longer knows them (`attach.unknown`: the agent restarted);
  - an upload the node refuses says why, and nothing is sent: a message never goes without the images it was meant to carry;
  - with `signed_commands`, an upload the machine wants the owner's OK for opens the grant question as the agent's **prompt** OK (an
    `agent.prompt` grant covers the upload and the message, `net/grant.ts`), never "Allow typing"; the line says **Allow it in the
    question, then send again.** and the images stay. The same holds when the message itself waits for that OK: the question never
    sends a message that names images (`net/useGrantFlow.ts`), so it goes once, from the composer;
  - a message whose answer was lost on the way (the window's link ended, or the machine did not answer the hub in time) says that it may
    have arrived and stays in the box. Sent again unchanged it goes under the same key, so the machine answers what it did the first
    time and the agent gets it once, images and text alike (F518530, `net/requestKey.ts`). A changed message is a new one. The machine
    keeps the last 256 keys and forgets them when its Agora restarts. Known gap: an adapter that took the message without answering in
    time (`adapter.no_answer`) is an answer of the machine, so sent again it is delivered a second time.
- **The conversation:** the sent message is the node's own entry; from ADR-0199 Amendment A it also names the images it carried (section
  5a).

## 5a. The images in a sent message's bubble (ADR-0199 Amendment A, built)

- **Where:** in the person's bubble, above its words (`components/ChatImages.tsx`, `chat-images` in `design/parts/chat.css`), kept to the
  bubble's end; no remove button. One picture keeps its own shape, at most 320 px on its longer side; several are 120 px squares that wrap.
  The node names them (upload id, the type it decided, the stored size) only once the agent took the message, so a refused message never shows any, and a message's images appear when the agent takes it, never at the end of its
  turn. The window holds the entry to the node's own bounds: at most 6, each a 16-byte id and one of the four types, and only on a person's
  text entry (`chatLine` in `net/chat.ts`).
- **The picture:** only the window that sent the message has it, remembered by upload id when the image is uploaded (`net/sentImages.ts`,
  memory only, the last 60). It is drawn beside the sending (`net/viewImage.ts`), so it never holds up the message; until then the composer's
  thumbnail stands there. Its name is the file's (the title) and its words say the type and size ("PNG image, 240 KB").
- **Large (t-16000):** a press on a picture opens it over the window (`components/ImageView.tsx`), as large as fits. Escape, Close and a press
  beside it close it, and the keyboard is back on the picture. The arrow keys and two buttons go through the pictures of the same message
  ("2 of 3"). **Save image** saves the copy the window holds: the image as it was sent up to 1 MiB, a larger one drawn again smaller, a
  moving GIF over that as one still picture. The window holds at most 24 MiB of these; past it the oldest open as their small copy, with
  nothing to save.
- **Elsewhere** (another window, a phone, a reload; ADR-0199 Amendment C): where the agent's machine offers `chat.image_read.v1`, a picture
  in view is read from it by itself, one at a time (`net/chatPictures.ts`), and opens large as above. One over 512 KB is a tile that a press
  loads ("Show, 3.0 MB" in it, "Show PNG image, 3.0 MB" as its name). Each has its box from the start, so one that comes late moves nothing
  the person reads: a 120 px square, and 240 by 160 px for one alone in its message in a window of 700 px and more, where it is shown whole.
  One that did not come says "The image could not be loaded." and a press asks again. One past its keeping (30 days, 64 MB an agent, 512 MB a
  machine, or the agent left the list) says "This image is no longer kept." While the machine is away nothing is asked for and
  the press says "Machine away", what was drawn stays, and the rest comes once it is back. The button keeps the keyboard from the press on. A picture whose size is not the one the conversation said is not read
  further. The window holds the last 60 in memory, at most 24 MiB of large copies, and forgets them with the session.
- **A machine that keeps none, or an image the browser could not draw:** a 56 px tile, an image icon and the
  size, its name "PNG image, 240 KB"; it does not open. The list is named "2 images sent with this message".
- **Copy** copies the words only.
- **Images with no words (ADR-0199 Amendment B, built):** for an agent whose machine offers `chat.images_only.v1` (and `agent.attach.v1`),
  Send goes with an image alone and the "Add a message" line is not shown; spaces alone are no words, so the message goes with empty text.
  Such a bubble is its images only: no empty line under them, no Copy, waiting or not (`UserText`). For any other agent Send still waits
  for words, as before. The terminal client says "You: 2 images (PNG · 240 KB, JPEG · 1.1 MB)" (`tui-chat-images`).
- **Tests:** `net/chat.test.ts`, `net/sentImages.test.ts`, `net/viewImage.test.ts`, `net/chatPictures.test.ts`, `components/chatImages.test.tsx`, `components/chatLog.test.tsx`,
  `components/composerImages.test.tsx`; e2e `scripts/e2e-image-paste.mjs` I12 (a GIF tile, a PNG picture and its large view, tiles only after a reload) and I13 (an image alone, Amendment B).
- **Drawn again:** the composer's unsent words and waiting images stay, per agent, for the window's connection when it is drawn again:
  the window crossing the phone width, or another agent opened and this one again (t-11898). Another agent's composer starts empty.
  An agent that ended meanwhile shows them too, to read, not to send (t-17828).
  A message sent before the person left and came back, which did not go, is said above the text box with its words and **Send again**
  (t-17861): a press puts it back into the box, before what is typed there, and the person sends it. Without a press it is in the box on
  the next visit. An agent that ended shows the words in full, to read, without the button. Together the two keep at most 6 images; the line under the box names the ones left out.
  Nothing being sent is kept, and an image already uploaded keeps its id for the same agent. The window holds at most 6 images (each at
  most 8 MiB) per agent this way.
- **When the page goes away** (t-13424). When the tab goes into the background or the page closes, it tries to keep drafts in
  session storage for the same tab, hub, person and agent, including chats already left. Signing out clears them. There is no write on
  each keystroke while the page is visible. Each snapshot allows 1.5 MiB of unsent image bytes across composers, in whole sets,
  without upload handles or previews: the open chats draw on it first, then the chats left, newest first (the ten newest of
  those are kept, with their words, t-13750). When a set does not fit, the tab keeps the words and warns on return
  before Send; a message that was sent and never answered then counts as a new one, since it lost its images. When storage refuses
  the snapshot, the tab gives up, in this order: the left chats' images, the left chats' drafts, the open chats' images (only when the
  page goes away by itself), then the task drafts below; never the open chats' words. The update notice's Reload waits while an open chat's images or its draft
  cannot be saved, and leaves what was stored as it was; a chat left whose
  images will not fit is named in the notice before Reload is pressed, with a way to open it (t-13424). A left chat whose images
  storage itself refuses at the press cannot be named before; it says so when it is opened again. If the browser denies
  storage or kills the page before it can save, the draft can still be lost.
- **A task's words** go into the same record: a new task, an edit and the note of a finish, the open form and at most ten closed ones,
  counted apart from the chats. They are taken out of it when the page asks for them, and Cancel, Lock, sign-out and another person
  forget them.
- **Keyboard:** each remove button is in the tab order before the text box, and Backspace at the very start of the box removes the last
  image, as chips do.

## 5b. Threats: the pictures kept on the agent's machine (T174)

This row belongs to the threat model's table; its T164 points here.

| # | Threat | Mitigation |
|---|---|---|
| T174 | The pictures of a conversation, kept on the agent's machine and read by a window (ADR-0199 Amendment C, `AgentImageRead`): someone outside the agent's projects reads one, a guessed id or path reads another agent's or another file, copies fill the disk, or a window asks without end | **Who:** the hub lets through only who may read that agent's conversation (`scope.rs`, a viewer included: the maintainer's decision), and records each read by agent; the node gates it as `chat.history`. **What:** the node looks under the named agent only, by 16 bytes written as hex, in a confined folder opened without following links; not held, no longer held and another agent's are one answer (`attach.unknown`); no path is taken or given back. The type is decided by the leading bytes (PNG, JPEG, GIF, WebP; never SVG). **Where:** `<data>/chat-images/<agent>/<id>`, private to the account, in no agent's read set. **How much:** 8 MiB a picture, 64 MiB and 1024 pictures an agent, 512 MiB a machine, 30 days, the oldest first; none where the policy keeps no conversation; gone when the agent leaves the list or at `agora history purge`. **Only what was given:** the copy is made before the message goes and is removed when the message is refused, cancelled while it waited or given up, and at the next start when the node ended between; until then it counts into the bounds. **Load:** pieces of at most 512 KiB, one open read a connection at the hub, one at a time read on the node, off the connection's own reader. **Residual:** in a full store a message that is then refused can have let the oldest pictures go; a picture a person sent stays on the agent's machine up to 30 days, where it went with the answer before; a secret shown in it is not found or replaced; it passes the hub in clear and is not stored there. Tests: `a_conversations_picture_is_read_back_until_its_agent_leaves_the_list` (agora-node `tests/control.rs`), `a_picture_stays_only_with_a_message_that_was_given` (same), `pictures_follow_the_policy_of_the_conversations` and `the_next_node_keeps_the_picture_of_a_message_that_was_given` (`transcript.rs`), `chat_images.rs`, `a_viewer_reads_a_conversations_pictures_one_at_a_time` (agora-hub `tests/server.rs`). |

## 6. Phone

- **In the agent's ⋯ (built, step 2):** while an agent's terminal is shown, the agent's ⋯ in the top bar (`CloseAgentMenu`, after History)
  has **Send an image** (icon `image`). It was first drawn in the tool row beside Clipboard and Preview, but that row is one row on a
  phone and had no room for a fourth button at 390 px. It is there only when that terminal takes images by the rules of section 2 (the
  same `paneImages` lookup: the machine offers `agent.attach.v1`, the kind says `path`; never a Shell, a chat or a closed agent);
  otherwise there is no item and no note. It opens the system picker from the tap itself (the input sits outside the menu), with
  `accept` as in section 5 and `multiple`. There is no `capture` attribute, so the system offers the camera and the library both.
- The picked files go to the terminal shown (`giveImages` in `terminal/paneImages.ts`), which sends them exactly as a paste: the same
  note, the same wait for the typing OK, the quoted path typed at the cursor with no Enter.
- The conversation uses the composer's own image button (section 5).
- The phone shrinks as the window does. A phone has no Alt+V, and paste stays as today's text paste.

## 7. Cost and code

- **Lazy chunk:** all of it (sniffing, shrinking, chunking, thumbnails) is one lazy module, `net/attachImage.ts`, loaded on the first image
  paste, drop or button press. The window entry gets only the button and the checks: about 1 KB, against about 18.7 KB of gzip headroom
  in the window (757,279 of 776,000 after b5347127d).
- **Off the hot path:** a terminal's paste listener only checks `files.length` before branching, so nothing moves into the PTY read or
  render path. The canvas work happens once per image, on the person's action.
- **Words:** en and tr keys go under `image-*` in `locales/*/web.ftl`.

## 8. Before → now

Nothing is moved or removed. New: the composer's image button, the phone's Send an image, and image paste, drop and Alt+V on an agent's
pane. An image paste on a pane, which did nothing before, now sends the image.

## 9. Open items (for agent-24, agent-258 and the leader)

Answered on 2026-12-20, and folded in above:
- **Per-session image support:** the window gets none; it stays inside the node (agent-258).
- **The path:** absolute, in the agent machine's form. It is quoted with that machine's `os` (agent-258).
- **The grant:** the node gates `agent.attach` as `agent.prompt` for the same agent: typing for a terminal agent, the prompt policy for
  a chat agent (agent-258, agent-249).

- **The `[paste]` field:** `AgentKind.paste_image` and `paste_image_prefix` in `agent.kinds` (schema dd021e2e4), with the window's
  rules in section 2 (agent-24).

Still open:
1. **Desktop drop from another machine:** the shell's `read_dropped_image` command (t-11721, agent-12). The page's side is in step 1, and it
   asks only when the shell sends a drop id.

## 10. Tests and gates

- **Unit:** sniffing by bytes (an SVG and a renamed text file are refused), shrinking keeps type and longest side ≤ 2048, chunking (sizes,
  order, one id, one retry), the path's quoting and prefix, the pane's note for each end (sent, refused, more than 6, held for the OK),
  which panes take images (capability, kind, chat agent, away), the desktop drop's id and the shell's reading, the composer's add,
  remove, Backspace and the 7th refused; what an image says besides its pixels (`net/imageMeta.test.ts`: a JPEG, PNG and WebP built with
  a camera's EXIF, GPS, XMP, IPTC, comments, thumbnails and trailing data come out without any of it, their pixel bytes untouched and the
  orientation kept; a JPEG's and a WebP's size from the header; a cut file refused when it cannot be redrawn).
- **e2e** (`scripts/e2e-image-paste.mjs`, a real hub and node with `agora-fake-agent`):
  - a PNG pasted into the pane of a terminal kind whose `[paste]` says `path` (`sh` under a kind of its own) types a quoted path, and
    the file exists under the node's attachments folder; a drop does too, a non-image is refused in words, and a text paste is as
    before;
  - a Shell whose manifest says `path` takes no image, and nothing is typed;
  - a JPEG the browser drew, with a camera's EXIF (GPS, orientation 6) and a comment added, reaches the node without them, its scan byte
    for byte and its orientation kept (I11);
  - with `AGORA_FAKE_ACP_IMAGE=1`, the composer's GIF fixture with "image-check" gets "image-ok", and the thumbnail goes (I8);
  - (unit, `components/composerImages.test.tsx`) a 7th image and a non-image are refused in words, the same ids go again after a refused
    message and are uploaded again after `attach.unknown`, an upload that needs the owner's OK sends nothing, and a viewer gets no button.
- **Also:** `reachable.json` rows for the composer's image button and the phone's Send an image; the Docker visual (the composer at rest
  does not move, since the button appears only with the capability); shots of thumbnails in both themes, at 1440 and 390; axe on the
  composer.
- **Steps, each pushed alone:**
  1. the pane paste and drop, with the desktop drop on another machine's pane through t-11721's command;
  2. the composer's thumbnails and Send;
  3. the phone's picker;
  4. Alt+V (built: `rendererImageKey.test.ts`, `keys.test.ts`, and e2e I9 in Chromium: an image on the clipboard types its path,
     text there gives the program `ESC v`).
