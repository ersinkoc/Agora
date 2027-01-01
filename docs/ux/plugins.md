# Plugins: sandboxed panels in the window

ADR-0114 (Accepted) lets community plugins add panels to the web window (and the desktop app, which loads it). This page is build steps
2 to 4. Step 2: the frame, its page policy, the message set with the rung-1 read capabilities, the window's header and marker, safe mode,
and loading a package from a local file for development. Step 3: plugins the hub's owner installs for the hub, and grants kept per person
on the hub ("Plugins installed on the hub"). Step 4: the reviewed, signed community catalog the hub fetches on its owner's command ("The
community catalog"; the hub side is built, the catalog's repository and key are the maintainer's to make).

The code is in `apps/web/src/plugins/` (`hub.ts` for the hub's plugins); the frame page and its loader are
`apps/web/public/plugin-frame.html` and `plugin-frame.js`; the hub's headers for them are in `crates/agora-hub/src/web.rs`; the hub's
package check, storage and messages are `crates/agora-hub/src/plugin_package.rs`, `plugins.rs` and `schema/agora/v1/plugins.proto`; the
catalog is `crates/agora-hub/src/plugin_catalog.rs` (with `sshsig.rs`, the signature check) and `crates/agora/src/plugincmd.rs`; a
sample plugin is `apps/web/plugins/sample/`. The author kit (roadmap M5.7) is `agora plugin new | check | pack`
(`crates/agora/src/pluginkit.rs`), the starter it copies (`apps/web/plugins/starter/`, with the types of `agora`) and reload on save
(`apps/web/src/plugins/devReload.ts`); see [Writing a plugin](#writing-a-plugin).

## What a plugin is

A plugin adds one to four panels. Each is shown in a pane like a built-in panel: offered in a pane's **Show…** menu and in the empty
pane's chooser under the plugin's own name, and kept in layouts by its id `plugin.<plugin id>.<panel id>`.

- **It draws only inside its pane**, in a sandboxed frame. It opens no overlays, dialogs or notifications.
- **It reads, never acts.** It can see what the person allowed (below) and nothing else. It cannot answer a request, send a prompt,
  start, stop or type into anything, change a setting, a theme or another plugin, or sign anything, in any rung.
- **It connects to nothing.** No fetch, WebSocket, WebRTC, image, font or page from any other origin. Towards the hub it can only make
  credential-less GET requests for the hub's own paths, whose answers it cannot read. Everything it runs is in its package.
- **The window names it.** The pane bar (and the tab, in a tab group) shows the plugin's name as plain text and the **Plugin** marker,
  with **development** for a plugin loaded from a file. The marker is the window's own and is in the theme floor (ADR-0113): no theme
  restyles it and the plugin cannot reach it.
- **Never in what needs you.** The approvals area, the "needs you" list, the attention dialog and the sign-in screens never show plugin
  content. A plugin panel's kind is `global` or `tool` only.

## The package

One file of at most 2 MiB: a JSON bundle (a zip would need a decompression dependency, and a flat map of names to bytes has no
folders, links or extra fields to get wrong).

```json
{ "agora-plugin-bundle": 1, "files": { "agora-plugin.json": "<base64>", "panel.js": "<base64>", "panel.css": "<base64>" } }
```

`agora-plugin.json`, the manifest:

```json
{
  "id": "sample-agents",
  "name": "Agent list",
  "version": "0.1.0",
  "author": "The Agora authors",
  "licence": "Apache-2.0",
  "min_agora": "0.3.0",
  "panels": [{ "id": "list", "kind": "global" }],
  "capabilities": ["agents.read", "theme.read"],
  "entry": "panel.js",
  "files": { "panel.css": "<sha256 hex>", "panel.js": "<sha256 hex>" }
}
```

| Field | Rule |
| --- | --- |
| `id` | lower-case letters, digits and `-`, at most 40 |
| `name`, `author` | one line of text (at most 60 and 100), no control or invisible characters; shown as text, never as the window's words |
| `version`, `min_agora` | `x.y.z`; a plugin that needs a newer window is refused |
| `licence` | required, at most 60 |
| `panels` | one to four `{ id, kind?, name? }`; `kind` is `global` (the default) or `tool` (bound to an agent's folder); nothing else |
| `capabilities` | the names described below. An unknown name refuses the package |
| `links` | one to eight `{ id, pattern, panel, label }` declarations, required with `links.handle` |
| `entry` | the one script that runs, a `.js` file of the package |
| `files` | every other file with its SHA-256 |

An unknown field anywhere in the manifest refuses the package: a newer manifest may ask for something this window cannot keep a plugin
out of.

**Checks.** The package is unpacked in memory and checked against the manifest's list (`plugins/package.ts`). Any of these refuses the
whole package and nothing of it is kept or run: over 2 MiB (checked before the file is read); not a bundle; a name with a folder, a path,
`..`, a drive or a leading dot; an entry that is not a file's bytes (a link, an object, a number); a kind of file a plugin cannot use
(scripts, stylesheets, images, fonts, JSON and text only); a file not in the list; a listed file missing; a wrong hash; more than 64
files. Each refusal has its own message (`plugin-error-*`).

**The same checks on the hub.** The hub checks a package with the same rules, in the same order and with the same codes
(`crates/agora-hub/src/plugin_package.rs`, a port of `package.ts`), so it refuses at install what a window would refuse at load. It reads
the JSON as the window does: one leading byte-order mark is dropped, a key given twice keeps its last value, `1.0` is `1`, base64 bits left
over are ignored, and texts are measured in UTF-16 units. A text with a lone surrogate (`"\ud800"`) is refused by both, and so is JSON with more than 64 objects and arrays open at once
(counted on the text, so even a deep value under a key given twice, which `JSON.parse` would drop, refuses the package in both). The two are held
in agreement by shared packages that both test suites check against one list (`crates/agora-hub/tests/fixtures/plugin-packages/`).

**Packing.** `agora plugin pack <folder> [--out <file>] [--write-hashes] [--watch]` packs a flat folder, then runs the window's checks on
the package (below, [Writing a plugin](#writing-a-plugin)). `node scripts/pack-plugin.mjs <folder> [--out <file>] [--write-hashes]` makes
the same package byte for byte without the checks; both refuse a file not listed, a wrong hash and a link, and neither packs `README.md`
or `agora-plugin.d.ts`.

### Link declarations

`links.handle` lets a plugin declare patterns for links to its own panels (ADR-0114 Amendment D).
The install screen lists the label and pattern of each declaration. The grant is off by default.

A declaration has a unique ID of one to 32 lowercase letters, digits or hyphens, the ID of
one of the plugin's panels, and a label of up to 40 visible characters. A pattern is at most
200 characters. It starts with at least two fixed printable ASCII characters and can contain
bounded repeats and character classes, as in `ENG-[0-9]{1,6}`. The window, hub and
`agora plugin check` apply the same checks. See [Link handlers](#link-handlers) for how a granted pattern appears in the terminal.

## The frame

A plugin panel's body is `<iframe sandbox="allow-scripts">`: never `allow-same-origin` (its origin is opaque, so it reaches none of the
window's storage, its IndexedDB signing key, its cookies or its connection to the hub), and no `allow-forms`, `allow-popups`,
`allow-modals`, `allow-top-navigation` or `allow-downloads`.

Its page is one the hub serves beside the window's files, `/plugin-frame.html` (ADR-0114 Amendment A), under headers of its own
(`web.rs`, `PLUGIN_FRAME_CSP`):

```
Content-Security-Policy: sandbox allow-scripts; default-src 'none'; script-src 'self' blob:; style-src 'self' blob: 'unsafe-inline';
  img-src blob: data:; font-src blob:; connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'; webrtc 'block';
  frame-ancestors 'self'
X-Frame-Options: SAMEORIGIN
```

- **Opaque on its own too:** the `sandbox` directive gives the page an opaque origin even when it is opened directly, outside any
  window, and the loader does nothing there.
- **No connections:** `connect-src 'none'`, WebSocket included; no images, fonts or pages from another origin. WebRTC is the one way
  out a page policy does not close in every engine (`connect-src` does not cover it, and Chromium does not enforce `webrtc 'block'`):
  the loader takes every `RTC…` constructor away, for good (not writable, not configurable), before the plugin's code runs. A frame the
  plugin makes has an opaque origin of its own, so the plugin cannot reach a fresh constructor through it, and no plugin script runs in
  it (no inline code, and a blob made in the plugin's frame does not load there). `'self'` lets the frame ask the hub for its own paths
  (a script, a stylesheet, its frame going to a hub page) without cookies, and it cannot read the answers.
  `webrtc 'block'` stays although no engine enforces it yet (Firefox and WebKit have it open, it is in the CSP Level 3 draft), so the
  frame is closed by its policy too the day one does; Chromium-based browsers (Edge, Chrome, the desktop app on Windows) log
  "Unrecognized Content-Security-Policy directive 'webrtc'" in their console for each plugin frame, by design.
- **Framed only by the hub's own pages:** `frame-ancestors 'self'` and `SAMEORIGIN`.
- **The window's policy is not loosened.** It gains only `frame-src 'self'`; every other path of the hub keeps its headers exactly
  (`X-Frame-Options: DENY`, `frame-ancestors 'none'`), so the frame page is the only page that can be framed. A frame can navigate itself
  only to the hub's own pages, which refuse to be framed. `web.rs` tests the headers of each path.
- The page itself holds the same policy in a `<meta>` (without what only a header can say: `sandbox`, `frame-ancestors`) for the
  development server, which sends no headers. A browser applies both, so the hub writes that `<meta>` from the header's own source
  when it serves the page: with the page's origin beside `'self'` too (`plugin_frame_page` in `web.rs`, t-2295). WebKitGTK 2.52
  matches `'self'` to nothing in an opaque frame, so a `<meta>` naming only `'self'` refused the loader that the header allowed, and
  the Linux desktop app drew no plugin. The development server still sends the file's own `<meta>`, so a frame there needs another
  engine than WebKitGTK. `web.rs` tests that the file's `<meta>` is the header's policy for a Host that does not parse.

**Why a page of the hub's, and a loader.** A blob page the window made would keep the window's policy as well as its own, so no script
could run in it without `blob:` in the window's own `script-src`; and Chromium does not let an opaque frame load a blob the window made
("Not allowed to load local resource"). So the page is the hub's, and its one script is the window's loader: it takes the checked files
from the window by message (the window sends them to that frame only), makes them into blobs inside the frame's opaque origin and runs
the entry. Stylesheets become `<style>` elements; `agora.file(name)` gives a `blob:` address of one of the plugin's images or fonts.

## Messages

A small set over `postMessage`, version 1 (`plugins/protocol.ts`). Every message is `{ agora: 1, type, … }`.

| From | Type | Fields | |
| --- | --- | --- | --- |
| frame | `boot` | | the loader is ready (once) |
| frame | `safe-key` | | the person pressed the safe-mode key while the frame had the keyboard (the loader's own word, below, "Safe mode") |
| window | `load` | `plugin`, `panel`, `granted`, `entry`, `scheme`, `lang`, `dir`, `files` | the checked files (once) |
| frame | `read` | `id`, `cap` | one answer |
| frame | `watch` | `id`, `cap` | an answer now and an `update` on each change (at most 16 at once) |
| frame | `unwatch` | `id` | |
| frame | `open` | `id`, `panel`, `agent` | `pane.open` (below, "Actions"); `panel` at most 40 characters, `agent` an id of at most 128 or `null` |
| frame | `focus` | `id`, `agent` | `agent.focus`; `agent` at most 128 characters |
| frame | `prepare` | `id`, `agent`, `text` | `prompt.prepare`; `text` at most 4,096 characters |
| window | `result` | `id`, `ok`, `data` or `error` | `error`: `not-granted`, `unknown-capability`, `unavailable`, `too-many`; for an action `not-granted`, `no-gesture`, `busy`, `unavailable`, `no-room`, `too-fast`, `bad-text`, and `data` is `null` once it was done |
| window | `update` | `id`, `data` | |
| window | `command` | `command` | the person ran one of the plugin's own commands (its id in the manifest) |

The window takes a message only from one of its own frames (by `event.source`: an opaque frame's origin is `"null"`). The frame's rate
comes first, at most 20 a second (a burst of 40): a message over it is not even read (a browser copies a message's data out only when
it is read). Then only a plain object is looked at, of a known type with exactly its fields (the scan stops past five) and a capability
name of at most 64 characters; a typed array, a Map or anything else is refused without being serialised or walked. Anything else is
ignored and counted; a message from no frame of the window is counted as a stray. The frame element carries its count
(`data-dropped`). The frame is **stopped** at its first malformed or oversized message, and nothing more it sent is read: reading a
message costs the window as much as the frame put in it, bounded per message only by memory, and the window's own loader never sends
such a message, so a working plugin is never stopped. Well-formed messages over the rate are dropped unread, and after 40 of them the
frame is stopped too. The pane says so, with **Start it again**.

**In WebKit the frame shares the window's thread.** Chromium runs the frame in a process of its own, so a busy plugin slows only its own
pane: a frame spending 3.1 s sending 300 arrays of 16 MB paused the window 0.14–0.2 s. WebKit, the desktop app's webview on macOS and
Linux, runs the frame in the window's own process and thread, so the window cannot run while the frame's script does: the same loop
paused the window 3.2–3.3 s (Playwright's WPE WebKit 27.2), of which only 50–140 ms was the window reading after the loop, within the
same budgets as Chromium; a 200,000-field object sent 20 times paused it 1.3–1.5 s (Chromium 0.5–0.7 s). Nothing the window does can
bound this: a loop that never ends freezes the window, the safe-mode key and the pane's menu included, until it is closed. In a browser,
`?safe` in the address then opens it without plugins. The desktop app shows no address, so it has ways into safe mode of its own that do
not need the page (below, and threat model T63).

In the frame the loader gives the plugin `agora`: `agora.read(cap)` (a Promise, rejected with an `Error` whose message is the code),
`agora.watch(cap, onData, onError)` (returns a function that stops it), `agora.file(name)`, `agora.open(panel, agentId)` and
`agora.focus(agentId)`, `agora.prepare(agentId, text)` (Promises, rejected as `read` is; an id over its bound is rejected with `too-long` before it is sent, so the frame
is never stopped for it), `agora.granted`, `agora.plugin`, `agora.panel` and `agora.scheme`.

## Capabilities (rung 1)

Each is read-only and scoped to what the person can already see. The bridge builds a view of its own for each plugin pane
(`plugins/projection.ts`) and answers from it; a plugin pane never receives the built-in panels' `PanelContext`, `PanelState` or
`PanelActions` (layout.md, "Not for plugins as it is").

| Capability | Answer | Never in it |
| --- | --- | --- |
| `agents.read` | each agent's id, name, kind, state, machine, project, closed | the terminal or its preview, requests, "does not ask" |
| `usage.read` | each agent's tokens, context percent and time since it started; the total tokens | money |
| `tasks.read` | each project's shared tasks: id, title, status, owner | held files, leases |
| `changes.read` | the bound agent's changed files with their diff lines | a secret file's content (counts only) |
| `chat.read` | the bound agent's newest 200 entries as the window shows them, already redacted (ADR-0089) | requests for approval and their ids |
| `theme.read` | the scheme and the colour tokens as the window draws them | |
| `pane.context` | the pane's id and kind, what it follows, and the bound agent's id and name | |

Lists and texts are bounded (500 agents, 500 tasks, 200 entries, 5,000 diff lines, 8,192 characters a text). `changes.read` and
`chat.read` answer `unavailable` for a pane bound to no agent. A read or a watch of an action's capability is `unknown-capability`.
Terminal reading and network are not in rung 1 and each needs an amendment to ADR-0114.

## Actions (ADR-0114 Amendment B, P1)

Four capabilities act on the window, granted like the reads and listed apart on the install screen, under "What it can do", with the words that it opens a pane, brings an agent to the front or prepares a message only when the person has just clicked or pressed a key in its pane, or run one of its commands. Nothing else is added: a plugin still never signs, answers a request, types into a terminal,
starts, stops or prompts an agent, or changes settings, themes or other plugins.

| Capability | `agora.…` | What the window does |
| --- | --- | --- |
| `pane.open` | `open(panel, agentId)` | opens one of the plugin's own panels in a new pane beside its own, as **split right** does but with a fair share of its row (below); a pane that already shows that panel with that binding comes to the front instead. A `tool` panel is bound to `agentId`, a `global` one takes none |
| `agent.focus` | `focus(agentId)` | a pane that follows the selection shows the agent (the window selects it); otherwise the pane that shows it comes to the front; otherwise it opens in a new pane beside the plugin's, with a fair share of its row |
| `commands.add` | `onCommand(fn)` | lists the manifest's `commands` under **Plugins** in the palette and Settings > Keyboard, where the person can give them keys; a command the person runs reaches the frame showing its panel ([keybindings](keybindings.md#plugins-commands-adr-0114-amendment-b-b6)) |
| `prompt.prepare` | `prepare(agentId, text)` | brings a chat agent forward as `focus` does and puts `text` in its message box, marked, for the person to read and send; it never sends it (below, "A prepared prompt") |

- **A command's turn** (B3, B6): when the person runs one of the plugin's commands (palette or key), the window sends `command` to the
  frame showing its panel, without putting the frame in use or focusing it, and for 2 s the frame may take one action. A command reaches a
  frame at most four times a second.
- **Only during the person's turn with the frame**, judged from what the window observes, never from the frame's word: the frame is in
  use (the person clicked into it or pressed Enter on it), has the window's focus, is on screen, and the window has the person's
  transient activation (`navigator.userActivation.isActive`). A click or a key inside the opaque frame gives the window activation, and a
  message the frame sends from a timer finds none (proven in Chromium and WebKit, `scripts/e2e-plugin-gesture.mjs`, and in the
  desktop app's own WKWebView on macOS and WebView2 on Windows, below); a click elsewhere
  also gives the window activation, but then the frame is inert and not focused. An engine without `navigator.userActivation` takes no
  action at all (`no-gesture`). Activation lasts about five seconds, so an action may come a moment after the click.
- **One gesture, one action.** A taken action ends the turn: the frame is inert again, and the window moves the keyboard to the pane it
  showed (the pane itself, never a terminal, a message box or a field inside it), so keys still on their way go nowhere that types. A
  refused action does not end the turn.
- **Never while the person decides.** While a dialog of the window is open (a Review, the attention dialog, a confirmation, a machine or
  a device asking to join), every action answers `busy` and nothing moves. A pane that moves restarts every request card's dwell (T44).
- **Never over the plugin.** No pane closes or is replaced, a pane that would be a tab over the plugin's own pane is not brought to the
  front (a new pane opens beside instead), and the layout's limits hold (32 panes, 6 levels: `no-room`, nothing changes). On a narrow
  window, where every pane is a tab of one group, every action answers `no-room`.
- **A fair share for a new pane** (t-5282). Split right halves the plugin's own pane. Beside a plugin pane of 35% that left the new pane
  17.5%, at 1440 px a message box about 90 px wide, where a prepared one-line text wrapped out of sight and had to be scrolled before it
  could go. So a pane an action opens in a row gets 1/n of a row of n, taken from the other panes in proportion to what each had (a
  lone plugin pane, or one wide enough that its half is that much, is just split in half). A row too crowded for that to reach the
  layout's smallest share (10%: a row that would hold more than 10 panes) gets the new pane as a tab instead, as a reopened pane is
  added: in the pane next to the plugin's, which keeps its place, and every share stays as it was. The person's own split right is
  unchanged.
- **Only what its view holds.** A panel must be one of its own; an agent must be one its granted view names (every agent of `agents.read`,
  the pane's own of `pane.context`). Anything else, an unknown id and a hidden one alike, answers `unavailable`.
- **Order and rate.** `not-granted`, then `no-gesture`, then at most one action a second with a burst of two (`too-fast`; only actions in
  the person's turn count, so a plugin's own timer cannot use up the rate its person's clicks need), then `busy`, then the panel or agent
  (`unavailable`) and the layout (`no-room`).
- The install screen: `docs/screenshots/plugin-grant-actions-dark.png` and `plugin-grant-actions-light.png`
  (`scripts/screenshots-plugin-grant.mjs`).

### A prepared prompt (B5)

- **Only into a chat agent's message box:** a structured agent the person can see and this window may type to. A terminal agent, an
  ended one and a viewer's window (no box to type in) answer `unavailable`. Never into an answer to a request, a Review, a reason for a
  Deny, a terminal, the team chat, a task, a setting or another plugin.
- **The person's draft is never touched.** Each message box on screen registers what it holds (`plugins/drafts.ts`); a box that holds
  text, the person's or a plugin's, answers `busy`. The text waits at most 5 s for its agent's box, which the action brings forward.
- **Text the window refuses (`bad-text`):** empty text; a control character other than a new line or a tab (a carriage return
  included); an invisible or direction-changing character (the one list of hidden characters, bidi overrides and isolates included);
  half of a surrogate pair; and a leading `/`, `!` or `#`. A slash command can switch a mode or end the agent, and an adapter around a
  tool made for a terminal may honour that tool's other prefixes (in Claude Code `!` runs a shell command and `#` writes to memory). The
  person sees exactly what would be sent.
- **Marked:** above the box one line: the Plugin marker, the plugin's name as plain text, "wrote this. Read it before you send it." and
  **Clear**. It stays until the text is sent or the box is empty.
- **Never sent by itself:** no message sends it, and the keyboard is never moved into the box. Send and Enter work only once the person
  has put the keyboard in the box themselves (a click or Tab into it), and Send is off for the surface's dwell (600 ms) after the text
  arrives, so a click or a key already on its way does not send it. A text longer than the box shows goes only once the person has
  scrolled it to its end (the line says how many lines it is), so a harmless top cannot hide what follows.
- **An agent that acts without asking** (started so, or in such a mode now): the line says so in the risk colour, and the first Send asks
  once more: "Send text a plugin wrote to an agent that acts without asking?" Its Send holds for the same dwell from when it appears, so a
  second click meant for Send cannot answer it.
- **Untrusted data:** once sent it is the person's prompt like any other; what the agent then does still goes through the node's policy
  and approvals. Nothing about it is signed, and the draft lives in this window only, never on the hub.
- Screenshots: `docs/screenshots/plugin-draft-{dark,light}.png` and `plugin-draft-risky-{dark,light}.png`
  (`scripts/screenshots-plugin-draft.mjs`, from the gallery).

## Link handlers

A desktop terminal can offer a link when the text under the pointer matches a granted
declaration from a development plugin or a hub-installed plugin. A hub grant's package
digest must match the package checked by the window. An older grant without this binding
or a replacement with changed declarations requires a new link review. The other
capabilities follow their existing grant rules. The window marks the match with a dotted underline and names the plugin
and the declaration on hover. Its own HTTP and HTTPS links take priority. If two
plugins match the same text, the first granted plugin in the Plugins list takes priority.

Clicking the match opens the plugin's declared panel, or brings it forward when it is
already open. The panel receives only the chosen text and declaration ID through
`agora.onLink((text, patternId) => …)`. The frame stays inert until you use it.
A dialog or decision card can hold the window's attention and postpone the action.

The window reads at most one terminal row at a time, with a 2,000-character row limit,
a 200-character match limit, and a shared 20,000-step matching budget. The window
holds one click per plugin while its panel starts, for up to five seconds. Safe mode
and revoking the grant turn link handling off. A changed declaration requires a new
grant.

The [Terminal ticket sample](../../apps/web/plugins/terminal-link) displays a clicked
`ENG-123` as text in its own panel.

## Grants

The manifest declares the capabilities; the install screen lists them in plain words (`plugin-cap-*`) and the person allows each one,
none by default (`plugins/grants.ts`). A capability not allowed answers `not-granted`. A version that asks for a capability the person was
never shown is **held**: its panels are not offered until the person looks again. "What it can see and do" changes a grant; the plugin's frames
start again with it. A development plugin's grant is kept in this browser's storage beside the package (`agora.plugins.grants.v1`); a hub
plugin's is kept by the hub for the person (below). The two never share a grant.

## Plugins installed on the hub

**The owner installs, on the hub's machine.** `agora hub plugin add FILE` checks a package (as above) and keeps it for the hub;
`agora hub plugin list` shows what is installed (id, version, name, what it asks to see, when); `agora hub plugin remove ID` removes one.
They work like `agora hub fleet`: run where the hub's folder is, by whoever can open it, and each add (refused or not) and remove is a row
of the audit trail as the owner's (`plugin.add`, `plugin.remove`; the row names the plugin where a row names its target, and a refused
package's row says why). No protocol message
installs or removes a plugin, so nobody installs one from a window, the owner's included. Adding a plugin whose id is installed replaces
it (another version). A hub keeps at most 16.

**What the hub keeps.** The package as it came (opaque bytes, never run), its SHA-256, and what it read from the checked manifest (id,
version, name, capabilities). Per person and plugin: the version a grant was given for, what that version asked for (`seen`, taken from the
installed manifest, never from the window) and what the person allowed. Removing a plugin forgets everyone's grant for it; removing a
person forgets theirs. The hub reads its store on every request, so a running hub follows `add` and `remove` at once.

**The window.** Once connected, the window asks the hub for the installed plugins (`PluginList`) and this person's grants
(`PluginGrantList`), fetches each package in pieces of at most 512 KiB (`PluginFetch`, by the listed SHA-256: a frame carries at most
1 MiB and a package up to 2 MiB), and checks it again exactly as a file: the bytes must hash to the listed SHA-256 and the checked
manifest must name the listed id and version, or the plugin is left out. Packages already checked are kept for the visit by their hash.
A hub plugin shows the **Plugin** marker without **development**, and "installed on this hub" in the plugins list.

- **Showing one is each person's choice.** A hub plugin nobody chose is listed as not shown; none of its panels is offered.
  **Look at it** opens the install screen; **Show it** sends the grant (`PluginGrantSet`: the id, the version and package shown, and the
  capabilities allowed), and the window changes only once the hub kept it. The hub refuses a grant for any other package than the installed
  one, so a package the owner put in meanwhile, even under the same version, is never taken as seen. **What it can see** changes it; **Stop showing** forgets the person's grant
  (`PluginGrantRemove`) and closes its panes. A hub plugin has no **Remove**: only the owner removes it.
- **A version that asks for more is held**, as for a development plugin: the grant names what the older version asked for, so its panels
  wait until the person looks again. One that asks for nothing new stays shown.
- **Removed on the hub, gone at the next load.** A plugin the owner removed is not in the next list, so a window that loads again (or
  signs in again) drops it, and a pane that showed it shows the "unknown panel" placeholder. A hub plugin is offered only while the hub's
  current list names it.
- **An older hub** that does not know these messages refuses them: the window then has no hub plugins.
- **A development plugin with the same id** stands in for the hub's in this browser, with its own grant in this browser; removing it brings
  the hub's back with the person's hub grant.

**Who may ask.** Every signed-in person, owner, member or viewer: each lists the installed plugins, fetches their packages and sets and reads
only their own grants. A plugin only reads what its person can already see in the window, and choosing what it may see changes nothing on
any machine, so a viewer may show a plugin too. The hub answers these itself; a request that names a node is refused
(`protocol.invalid_message`, `target_node`). Setting and removing a grant are audit rows of the person (`plugin.grant`, `plugin.ungrant`).
The messages are in `docs/specs/protocol.md`, "Plugins (ADR-0114)".

## Status and notices (ADR-0114 Amendment C, P3)

In **Plugins**, allow **Show a short line at the bottom of the window** or **Show you a short notice** to let that plugin contribute
to the window. You can move its status segment up or down in the plugin order and mute its notices without taking away the
permission. A plugin that adds either permission in an update waits for you to review it.

- `agora.status(text, { icon, tone })` keeps one segment while at least one of the plugin's panels is open. The window shows up to
  three, in the chosen order, after its own status items. A click brings that plugin's existing panel forward. Pass `null` to clear
  the segment. In a segment the window's "Plugin" marker is only its icon, so the segment keeps its room; the marker's words (and "development") are in its tooltip and in the segment's accessible name. Text is limited to 32 characters and updates within one second coalesce to the latest. Narrow windows and phones hide
  the segments.
- `agora.notice(text, { icon })` asks the window to show one notice for six seconds, with **Open** and **Dismiss**. The notice
  may contain up to 120 characters. Notices are limited to one every 30 seconds and ten per hour per plugin. Repeated text within
  five minutes is dropped. A notice arriving during a decision answers `busy` and is dropped. The queue holds at most three
  other notices and drops entries older than 30 seconds. The phone and background windows answer `unavailable`. Repeated
  `too-fast` results count toward the plugin's stop limit for this window.

The window renders plain one-line text with the Plugin marker and the plugin's name. Optional icons are `check`, `clock`,
`gauge`, `branch`, `terminal`, `code`, `upload`, `download` and `puzzle`. Status tones are `neutral`, `working` and `done`.
The loader rejects oversized fields with `too-long`. The window rejects unsafe text or an invalid tone with `bad-text` and an
unknown icon with `bad-icon`. Without permission the call answers `not-granted`. A notice can be read by assistive technology
without moving focus. Open and Dismiss are window actions. Plugin notices stay inside this window.

## The community catalog

ADR-0114 decision 7: a public repository of reviewed plugin archives, separate from the theme catalog, with an index signed by the
catalog's key. **Off until the hub's owner turns it on.** The hub, never a browser, fetches it, and only on the owner's command on the
hub's machine; nothing is installed, upgraded or fetched on its own, and no protocol message installs anything.

**The owner, on the hub's machine** (like `agora hub themes`, by whoever can open the hub's folder; every command is an audit row as the
owner's, refused or not):

| Command | What it does |
| --- | --- |
| `agora hub plugins key set FILE` | Pins the catalog's public key (its `.pub` file, one `ssh-ed25519 AAAA…` line, or an allowed-signers line `agora-plugin-catalog [options] ssh-ed25519 AAAA…`, options such as `namespaces="agora-plugin-catalog"` allowed; only the key is kept) and prints its fingerprint as `ssh-keygen -l` does, to compare with the one the project publishes. A private key, or a line with two keys, is refused and nothing of it is kept. Pinning another key forgets the catalog fetched under the old one (`plugin_catalog.key`, with the fingerprint); each key's serial floor is kept (below). |
| `agora hub plugins on` / `off` / `status` | The switch (off by default), the pinned key's fingerprint (or that there is none: then the catalog cannot be used at all), and the last fetch: how many plugins, the index's serial, when and from where. |
| `agora hub plugins update [--url URL]` | Fetches `index.json` and `index.json.sig` beside it, checks the signature under the pinned key over the index's exact bytes before reading any of it, refuses an index below the pinned key's floor (below), reads the entries strictly (each one with a problem is refused and named, the others are kept), and replaces the stored catalog in one transaction. It names each installed plugin the catalog has a newer version of. It installs nothing. Without `--url`, the last address. |
| `agora hub plugins install ID [--yes]` | Fetches that plugin's archive, refuses it unless its size and SHA-256 are the signed entry's, checks it as a window checks a package, refuses it unless its manifest's id, version, name, author, licence and capabilities are the entry's, shows what it asks to see and asks (`[y/N]`); only then keeps it through the hub's plugin storage (as `agora hub plugin add` would, `plugin_catalog.install`). With no terminal to ask in, only `--yes` installs. Refused while the catalog is off, without a key, or before an update under the key pinned now. When the owner answers, all of this is checked again in the transaction that keeps the package: if meanwhile the catalog was turned off, another key was pinned, an update changed or dropped the entry, or the plugin was installed, upgraded or removed by another command, nothing is kept (`changed.catalog`, `changed.installed`, or the refusal above). |
| `agora hub plugins upgrade ID [--yes]` | The same for a newer version of an installed plugin: **what changes in what it asks to see comes first** (what it asks to see more, what it no longer asks for, what it still asks for), then the version, then the question. A version not newer than the installed one is refused. Each person who allowed the old version is asked again in the window if the new one asks to see more (as for any new version). |

Everything printed that came from the catalog (ids, names, authors, field names, the address) has every control, invisible and
direction-changing character written as a visible escape (`\u{1b}`), so a catalog cannot drive the owner's terminal.

**What the hub checks.**

- **The signature, first.** `index.json.sig` is an SSH signature (`ssh-keygen -Y sign`, PROTOCOL.sshsig, the format of the release files)
  with the namespace `agora-plugin-catalog`, checked in the hub with `ring` (no program is run): made by the pinned key, for that namespace,
  over exactly the bytes fetched. Anything else refuses the whole index and changes nothing. The index lists every archive's SHA-256 and
  size, so the one signature covers every archive it names.
- **No going back.** `serial` must not be lower than the last index the hub accepted under the same key: an old signed index (with a version
  withdrawn since) cannot be served again. The same serial again is fine only with the same bytes (its SHA-256 is kept with the serial);
  the same serial with other bytes is refused. Each key has its own floor, kept by its fingerprint and checked again in the transaction
  that keeps a new index, so two updates at once cannot lower it. Pinning another key does not erase a floor: pinning a key again finds
  its floor where it was. A key never pinned on this hub starts with no floor (trust on first use: a rotation starts the serial anywhere).
- **Fetching** is the theme catalog's: `https://` (plain `http://` only to this machine), no redirect (a 3xx is a refusal), an archive only
  from a relative path under the index's folder on the same host; index at most 256 KiB, signature 8 KiB, archive 2 MiB; each step at most
  10 s and each command 120 s.
- **The index** is read strictly: the format marker, no field it does not know at either level, at most 200 entries, each field of a closed
  kind (below), only the rung-1 capability names.

**What a window shows.** While the catalog is on, the plugins dialog lists, under **From the hub's catalog**, each plugin not installed on
the hub (or newer than the installed version): its name, version, author, licence and description as text, what it asks to see in plain
words (`plugin-cap-*`), and the command the hub's owner runs on the hub's machine (`agora hub plugins install ID`, or `upgrade ID`), as
plain text to copy. Nothing in a window installs. The window asks the hub with `PluginCatalogList` (`docs/specs/protocol.md`, "Plugins
(ADR-0114)"); an older hub refuses it and the window shows no catalog; safe mode asks nothing.

### In the gallery

The **Gallery** under Settings → Plugins (`#/catalog/plugins`, ADR-0120) shows the catalog's plugins as cards with their screenshots, popularity and
day, what each asks to see, and the owner's command to copy; see [themes.md, "The gallery"](themes.md#the-gallery). The Plugins
dialog's catalog list links to it.

### The catalog's repository (for the maintainer)

The repository does not exist yet; the hub's default address is a placeholder that can never resolve (`plugins.agora.invalid`), so an owner
gives the real one with `--url` once. Its layout:

```
agora-plugins/
  index.json                                   the signed index (below)
  index.json.sig                               its signature
  agora-plugin-catalog.pub                     the catalog's public key (its fingerprint is also published in Agora's docs)
  plugins/<id>/<id>-<version>.json             each reviewed archive, as `scripts/pack-plugin.mjs` packs it
  plugins/<id>/src/                            the readable source the archive is packed from
  plugins/<id>/README.md                       what it does, its author and licence, a link to its own repository
```

```json
{
  "agora-plugin-catalog": 1,
  "serial": 7,
  "plugins": [
    {
      "id": "sample-agents", "name": "Agent list", "version": "0.2.0", "author": "The Agora authors", "licence": "Apache-2.0",
      "description": "Lists the agents and their states in the theme's colours.",
      "capabilities": ["agents.read", "theme.read"],
      "sha256": "<the archive's SHA-256>", "size": 1834, "file": "plugins/sample-agents/sample-agents-0.2.0.json"
    }
  ]
}
```

| Field | Rule |
| --- | --- |
| `agora-plugin-catalog` | `1` or `2` (ADR-0120: adds `added`, `popularity` and `screenshots` below); a hub refuses a newer format, and a hub before ADR-0120 refuses `2` |
| `serial` | a whole number from 1 that only grows: one more on every signed release |
| `id`, `version`, `name`, `author`, `licence`, `capabilities` | exactly the archive's manifest (the hub refuses an archive whose manifest differs); `licence` is an SPDX identifier and required |
| `description` | optional (empty is the same as missing), one line of at most 300 characters, no control or invisible characters |
| `sha256`, `size` | of the archive file exactly as served; at most 2 MiB |
| `file` | the archive's path under the index's folder: letters, digits, `.`, `_`, `-` and `/`, ending in `.json`, no `.` or `..` part |
| `added` | format 2 only, optional (ADR-0120): the day the catalog first listed it, `YYYY-MM-DD`; a day after the update's (UTC) refuses the entry |
| `popularity` | format 2 only, optional: a whole number from 0 to 1 000 000 000 the catalog publishes (for example the source repository's stars at release); Agora never counts installs |
| `screenshots` | format 2 only, optional: at most 4 `{ "file", "sha256", "size", "alt" }`: a path as for `file` but ending in `.png` or `.webp`, the SHA-256 and size (at most 512 KiB) of the image as served, and an optional one-line `alt` of at most 200 characters. The hub fetches each one during `update` and keeps it only when its size and SHA-256 are the entry's, its first bytes are a PNG or WebP of the kind its name says, and it is at most 2560 × 1600 pixels (at most 32 MiB of screenshots per catalog); one that fails is named (`cli-hub-plugins-shot-refused`) and dropped, and the plugin is kept |

**Review.** Every addition and every update is a pull request reviewed by a person; the licence is required; minified or obfuscated code
is refused (the source in `plugins/<id>/src/` is what is reviewed, and the archive must be what `pack-plugin.mjs` makes of it); and CI
checks the manifest, the sizes and hashes, that the index entry says what the manifest says, and that the capabilities are what the
description says the plugin needs. The hub repeats every check it can on its own.

**The key, once.** On a machine kept offline, `ssh-keygen -t ed25519 -C agora-plugin-catalog -f agora-plugin-catalog`, with a passphrase.
The private key never goes into a repository, CI or any hub. Publish `agora-plugin-catalog.pub` in the catalog's repository and its
fingerprint (`ssh-keygen -l -f agora-plugin-catalog.pub`) in Agora's documentation and release notes, so owners can compare what
`key set` prints.

**Each release.**

1. Merge the reviewed pull requests.
2. Write `index.json` with `serial` one more than the last, each entry's `sha256` (`sha256sum`) and `size` (`wc -c`) of the archive as committed.
3. Sign it: `ssh-keygen -Y sign -f agora-plugin-catalog -n agora-plugin-catalog index.json` (writes `index.json.sig`).
4. Check it as a hub would: with an allowed-signers file holding `agora-plugin-catalog ssh-ed25519 AAAA…`,
   `ssh-keygen -Y verify -f allowed_signers -I agora-plugin-catalog -n agora-plugin-catalog -s index.json.sig < index.json`.
5. Commit `index.json` and `index.json.sig` together. Never change `index.json` after signing: any change is a new serial and a new signature.

**Withdrawing a version** is a release (a new serial) without it, or with the version before it. Once that index is accepted, a hub
never goes back to an older index that still lists it (the serial), but a hub that installed it keeps it: `upgrade` never goes back.
Tell owners to remove it (`agora hub plugin remove ID`) and install the listed version again.

**Rotating the key, or after a leak.** Make a new key as above, publish its public half and fingerprint, say why (a leak is announced at
once), and sign the next index with it, starting the serial anywhere. Each owner pins the new key with `agora hub plugins key set FILE`:
the hub forgets the catalog fetched under the old key, so nothing verified under the old key is offered again (the old key keeps its floor,
in case it is ever pinned again; the new key, never pinned before, starts with none). A hub that has
not pinned the new key refuses the new index (another key) and keeps what it had. Plugins already installed stay installed; an owner removes
one with `agora hub plugin remove ID`. What a leaked key can and cannot do is threat-model row T68.

## Safe mode

`?safe` in the address, or the safe-mode key **Ctrl+Alt+Shift+S** (⌘⌥⇧S on a Mac, by the key's place), opens the window with no plugins
and the built-in theme (`plugins/safe.ts`): nothing is asked of the hub, neither the plugin store nor the theme store reads this browser's storage, so another tab's
change cannot bring a stored theme back either, and a choice made in safe mode holds for that visit only. A note says so, with
**Leave safe mode**: in the main window at the end of the status line, on a phone at the top of the screen, and on the other pages
floating at the bottom (t-395: floating over the main window, it lay on the composer's send button). A pane that showed a plugin's panel stays where it was, named **Plugin panel**, and says that plugins are off in
safe mode (never the panel's internal id).

The key is heard by the window first, in the capture phase, before any handler of the page's own; no plugin, theme or keybinding can
change it. A key pressed while a plugin's frame has the keyboard goes to the frame, so there the frame's loader, the window's own code,
hears it first (a capture listener on the frame's window, set before any of the plugin's code runs, reading the key through the getters as
they were then) and sends `safe-key` (t-2922). The window acts on it only while it has the person's transient activation, which their
key press in the frame gives it and no script can make, and only while the keyboard is in that frame or on nothing of the window's. The
loader sends it only for a key the person pressed (`isTrusted`), never for one the plugin dispatches. A plugin that sends `safe-key`
with no input of the person's behind it changes nothing and is not stopped for it (a well-formed message). What remains: a plugin can
reload the window into safe mode during the few seconds after the person's own key press or click in its frame, or after a click on the
page itself; the window then opens with the plugins off, and any unsaved state in the window is lost. Where a browser has no
`navigator.userActivation`, the word is ignored and a click outside the frame first is still needed. Shown by
`scripts/e2e-plugin-sandbox.mjs` in Chromium and WebKit: the key from a frame in use, the stealer's frame, and a plugin forging the word
(that check runs no script in the page until it has read the address, since Playwright's evaluate and its waits are a user gesture to
Chromium). It is a fixed key (`keybindings.md`), and in safe mode the keys are the defaults. **Open in safe mode** is also in every plugin pane's menu (⋯) and in the command palette, for the mouse and for the desktop
app, which shows no address.

**In the desktop app** two more ways into safe mode belong to the app itself, not the page, so they work even when a plugin has frozen
the page (as it can in WebKit, the app's webview on macOS and Linux, below):

- **Open in Safe Mode** in the app's own menu: on a Mac, the Help menu of the menu bar; on Windows, the window's system menu (Alt+Space,
  or a right-click on the title bar), as the app has no menu bar there (t-3979), and it takes no key from a terminal; on Linux, the menu
  button at the start of the title bar GTK draws (GNOME on Wayland; ADR-0048 Amendment E item 7, t-4131). Where the window manager draws
  the frame (an X11 session, a desktop that asks for server-side frames) Linux has no such menu: only `--safe` below. The menu is drawn and run by the app, while the
  page runs in the webview's separate web process, so it answers while the page cannot. It starts the app again with `--safe`, and
  the hub opens again in safe mode at its start page; asking the frozen page to load `?safe` does nothing, as the web process handles
  the load and never comes back to it. With WebKitGTK 2.52 on Linux (while Linux still had the item, before t-3979), with a frame looping for good, the item (activated through the
  accessibility interface) started the app again in safe mode, and WebKit ended the frozen web process about 10 s after the old app
  quit; macOS is not tested. On the connect screen the item makes the hub open in safe mode once connected.
- **`--safe`** at start (`agora-desktop --safe`; on a Mac `open -a Agora --args --safe`) opens the hub in safe mode before any
  plugin runs.

Holding a key at start (Shift, as some Mac apps do) is not built: reading a key's state before any window exists needs code for each
system, which belongs in `agora-platform`, and Wayland does not tell an app without a focused window which keys are down.

**The focus is the person's.** A plugin's frame is `inert` until the person clicks into it (or presses Enter on it), and inert again as
soon as they click or move the focus anywhere else in the window; focus that reaches a frame not in use is sent back to the window.
`inert` does not stop a frame's own `window.focus()` from taking the keyboard, and sending it back is a race a frame asking every few
milliseconds wins, so a frame that takes the keyboard while not in use 3 times within 10 seconds is stopped: its pane says it "kept
taking the keyboard" and offers to start it again (a plugin that focuses its own text box once after it loads takes it once). This is
Chromium's case; WebKit keeps an inert frame from taking the keyboard at all, so there such a frame keeps running and the key reaches
the window anyway. So a
plugin can never take the keyboard by itself or keep it: while the person is using the frame, a key goes to the frame (as any key does
in a frame), and one click outside it hands the keyboard back to the window. The first click into a frame gives it the keyboard at once.
The safe-mode key works from inside a frame too, whether the person is using it or it took the keyboard (t-2922, below, "Safe mode").

**In Chrome a quick second click can be lost** (a Chromium limit, t-2754, e163cf57b). A click that comes about 150 ms after the one
that put a frame in use can land on the frame's element in the window and never reach the plugin: on the Mac's Chrome 158, 18 of 180
such clicks were lost, none at 500 ms; blackview's Chromium 156 lost none at 150 ms and most at 10–20 ms; WebKit lost none
(`scripts/e2e-plugin-second-click.mjs`, one try per trial). What decides it is the window's CSS animations running before the first
click (a working agent's mark): with every animation off, 0 of 60 were lost, but pausing them only from that click on did not help.
No window-side fix keeps the window's motion, the inert rule (ADR-0114 decision 4) and clicks the plugin really received, so none is
built; a person's quick second click on a plugin's button may need repeating.

In safe mode **Plugins** lists the plugins this browser keeps by their names only (nothing is checked or run) and **Remove** forgets
one, so a plugin that misbehaves can be taken out without running it.

## Development loading

**Plugins** in the command palette opens the list. **Load from a file…** checks a package and shows the install screen; **Add plugin**
keeps it in this browser only, with the **development** marker wherever it shows. It works without the hub. At most four are loaded;
each start checks every kept package again, exactly as a new file, and leaves out one that no longer passes. Nothing is sent anywhere.

### Reload on save

Where the browser has the file picker that lets a page read a file again (the File System Access API: Chrome, Edge and other
Chromium-based browsers), **Load from a file…** uses it, and the plugin's file is watched for the rest of the visit (`plugins/devReload.ts`):

- **About once a second** the file's time and size are looked at. A change is read once it has held for one look, so a package still
  being written is not (`agora plugin pack --watch` also writes the package whole, by renaming).
- **A package that passes** the checks, exactly as a new file, takes the old one's place with the grant the person gave, so its frames
  start again: a new frame, booted afresh and inert until the person clicks into it. A capability the person was never shown **holds**
  the plugin, as any new version does; nothing is granted by a reload.
- **A package that fails**, or a file that now holds another plugin or can no longer be read, is not loaded: the last package that passed
  keeps running, and the pane says why above the frame, in the window's words (and the plugins list too).
- **Only development plugins** loaded through that picker are watched, never in safe mode, and never past the visit (the browser asks
  again before a page reads a file it was given in an earlier visit). The plugins list says **Starts again when its file changes** for
  each one watched.
- **Elsewhere** (Firefox, Safari, the desktop app's WebKit) the file is chosen as before and the list says a changed plugin is loaded
  again by hand: a file chosen with a file input cannot be read again once it changes (Chromium refuses with `NotReadableError`).

## Writing a plugin

The author kit makes this a short loop, all on the author's own machine (`agora hub plugin …` is the hub owner's, for installing on a hub):

```
agora plugin new my-plugin                                                 # a folder from the starter
agora plugin pack my-plugin --out my-plugin.json --write-hashes --watch    # pack on every save
# in the window: Plugins, Load from a file…, my-plugin.json; edit panel.js and save
agora plugin check my-plugin                                               # or check my-plugin.json
```

- **`agora plugin new ID [FOLDER]`** copies the starter (`apps/web/plugins/starter/`, built into the binary) into `FOLDER` (by default
  `./ID`) with the manifest's `id` and `name` set to `ID`: `agora-plugin.json`, `panel.js`, `panel.css`, a `README.md` and the types
  `agora-plugin.d.ts`. The new folder passes the window's checks before anything is written, and it never writes into anything that exists.
  An id the window would refuse is refused.
- **`agora plugin check FOLDER|FILE`** runs the window's own checks on a folder (packed in memory) or a package: the hub's Rust port of
  `plugins/package.ts` (`agora_hub::plugin_package`), held to the window's by the shared packages in
  `crates/agora-hub/tests/fixtures/plugin-packages/`. It says what passes, or what would be refused as a stable code (the window's
  `plugin-error-*` codes, plus `not-a-file` and `unreadable`) and a sentence (`cli-plugin-error-*`).
- **`agora plugin pack FOLDER [--out FILE] [--write-hashes] [--watch]`** makes the package `scripts/pack-plugin.mjs` makes, byte for byte,
  then runs the same checks on it and writes nothing it refuses. `--write-hashes` writes each file's SHA-256 into the manifest first
  (as `JSON.stringify(manifest, null, 2)`, only when that changes it); `--watch` (with `--out`) packs again on every change in the folder
  and keeps going past a refusal. The package is never written into the folder itself.
- **What is read** is bounded: at most 1,024 entries of the folder, each file opened without following a link (a link, a sub-folder or a
  device is refused as `not-a-file`), and all files together within the package's 2 MiB. Only names the folder lists are read, never a
  name from the manifest, so a manifest listing `../secret` is refused as `missing` without reading it. Names and fields from a package are
  printed without control or invisible characters.
- **Byte for byte:** `crates/agora/tests/fixtures/plugin-kit/` holds packages the mjs made (a manifest's own file order, its bytes as
  written, a CRLF script, a PNG, `--write-hashes` rewriting a manifest with `files` in the middle); `crates/agora/tests/plugin_kit.rs` holds
  the command to them, and runs the mjs itself where `node` is installed, and `apps/web/src/plugins/kit.test.ts` holds the mjs to them.

**Types.** `agora-plugin.d.ts` (in the starter, and in every new folder) describes `agora`, what each capability answers, the read errors
and the messages under them. With `// @ts-check` and `/// <reference path="agora-plugin.d.ts" />` at the top of a plain JavaScript entry
(the starter has both), an editor checks every call. They cannot drift from the window: `apps/web/plugins/kit.check.ts` (`npm run
typecheck`, `tsc -p plugins`) holds each of them to the window's own type, exactly (`Capability`, `ReadError`, the bridge's `Answers` in
`plugins/projection.ts`, `Inbound` and `Outbound` in `plugins/protocol.ts`), and type-checks the starter's script against them;
`apps/web/src/plugins/kit.test.ts` holds the members of `AgoraPlugin.Api` to the object the loader (`plugin-frame.js`, plain JavaScript)
makes, and the message types to the ones it sends and takes.

The sample (`apps/web/plugins/sample/`) lists the agents and their states in the theme's colours:

```js
agora.watch('theme.read', (theme) => { /* set --surface-0, --text, … from theme.tokens */ });
agora.watch('agents.read', (data) => { /* draw data.agents with textContent */ }, (e) => { /* e.message is "not-granted" … */ });
```

Draw with `textContent`, not `innerHTML`: agent names are other people's text. Bundle everything into the entry script; only the entry
runs.

## Tests

- Unit (`apps/web/src/plugins/*.test.ts*`): the package checks (and the shared packages the hub checks too), the message filter by source,
  type, size and rate, grants, the store, the projection (no approvals, terminal data or actions), the registry's host-set facts, the
  marker and safe mode; reload on save (a change read once it held, a refused change keeping the last package with the reason above the
  frame, a new capability held, a new inert frame per package, nothing in safe mode) and the author kit (the mjs against the shared
  packages, the starter, the types' names); hub plugins (`hub.test.ts`, `hubDialog.test.tsx`): loaded in pieces and checked again, grants
  kept on the hub and read back, gone once removed, held on a new capability, left out when the bytes or the list do not agree, none from
  an older hub or in safe mode, a development plugin standing in with its own grant, and the dialog without Remove.
- Author kit (`crates/agora/tests/plugin_kit.rs`, `crates/agora/src/pluginkit.rs`): `new`, `check` and `pack` as the binary, byte for byte
  against the mjs's packages, every refusal (a hash, an unlisted file, a sub-folder, a link, a kind of file, a name outside the folder,
  over 2 MiB), and `--watch` packing again past a refusal; the types against the window's by `tsc -p plugins`.
- Hub: the package check agrees with the window on the shared packages (`tests/plugin_package_agreement.rs`); storage, pieces, the cap
  and grants (`src/plugins.rs`); over real sockets, owner, member and viewer each list, fetch and keep grants of their own, a node named is
  refused, and a removed or replaced package is not served (`tests/plugins.rs`); `agora hub plugin add|list|remove` with its audit rows
  (`crates/agora/tests/hub_cli.rs`); golden fixtures of the messages (`schema/fixtures/plugins/`).
- Hub (`web.rs`): the exact headers of each path; only `/plugin-frame.html` has the frame page's.
- Real browser (`scripts/e2e-plugin-sandbox.mjs`, headless Chromium, and WebKit with `--engine webkit`, both in CI, under the hub's
  headers per path, read from `web.rs` by `scripts/hub-headers.mjs`; both hosts and the STUN and TURN listeners are first shown reachable
  from a plain page, so a refusal inside a frame is the frame's own): every probe of ADR-0114's Verification list fails from inside a frame, and so do a fetch to a hub endpoint
  and the frame going to a blob page it made, judged by the servers' request logs; WebRTC to a STUN and a TURN server reaches neither
  (judged by a UDP and a TCP listener), the `RTC…` constructors are gone for good and no frame the plugin makes hands one back; four
  malformed or oversized message (an unknown type, a long name, a 16 MB array, a 200,000-field object) stops the frame at once, as do
  40 well-formed messages over the rate, without stalling the window (in WebKit, without stalling it after the frame's own send loop,
  which it cannot preempt); a plugin's frame has the keyboard only while in use and a plugin taking the focus while not in use is stopped (also with the CPU
  slowed, `E2E_CPU_THROTTLE`), and the
  pane's menu opens safe mode, whose plugins dialog removes a kept plugin; the marker stays whole in a narrow pane; the frame page
  opened on its own is opaque and reaches nothing; the loader is asked for without an `Origin` header (the hub's proxy rule refuses `Origin: null`); a granted read
  answers and one not granted says so; the header cannot be covered; `?safe` and the key load no plugin and the built-in theme; a
  package loads through the dialog.
- Actions (Amendment B): unit, the filter's `open` and `focus` (five fields, the bounds, the action rate), an action's capability read as
  `unknown-capability`, where each lands in the layout (`actions.test.ts`: beside, brought to the front out of a maximized pane, never a
  tab over the plugin, never closing a pane, `no-room` when full or narrow), and the frame's checks (`panel.test.tsx`: no activation or
  no `navigator.userActivation` is `no-gesture`, one action a turn, only agents its view holds, only its own panels, `not-granted`,
  `busy`); real browser (`scripts/e2e-plugin-gesture.mjs` for the engine facts, and `scripts/e2e-plugin-actions.mjs` in the real window,
  both under Chromium and WebKit in CI): a timer's action is `no-gesture` and moves nothing, a click's is taken and puts a new pane beside
  with the keyboard on that pane itself and the frame inert, a second action of the same click is `no-gesture`, `not-granted` and
  `too-long` stop nothing, an action of a frame still in use and focused after the click's activation ran out (7 s, no input) is
  `no-gesture` (t-5274: without that case the script stayed green with the window's activation check removed), an open dialog makes it
  `busy`, and a panel already shown is brought to the front. A prepared prompt
  (B5) against a hub and structured agents (`scripts/e2e-plugin-prepare.mjs`, Chromium and WebKit in CI, t-5268): the text lands
  marked in the agent's box with the keyboard left where it was; a scripted click on Send and Enter deliver nothing, also after the
  dwell, until the person comes to the box; a text longer than the box goes only once scrolled to its end; to an agent that acts
  without asking the first Send asks once more, and that question's Send holds for the dwell. Each Send delivers it exactly once,
  counted in the agent's own input.
- The gesture proof in the desktop app's own webview, macOS (2026-11-30, t-317): the 15 checks of `scripts/e2e-plugin-gesture.mjs`,
  with the same window and frame pages and the hub's frame policy, inside `apps/desktop` (Tauri 2, the system WKWebView, WebKit
  22625.2.8.11.9 on macOS 27.2.1, Apple M4) passed in three runs out of three; activation lasted about 5.1 s. The driver was a
  local build of the app, not committed: the window opened the test page as its first page, and a thread read `click X Y` and `key`
  lines and gave the window the matching mouse-down/up and key-down/up events through `NSWindow sendEvent:`, the path AppKit delivers
  real input on, so WebKit took them as the person's; the page reported what it observed to the test's server, as the webview has no
  console to read. Two conditions on a Mac: the screen must be unlocked (a locked screen hides every window, and WebKit then slows the
  frame's timer to once a second and stops it), and the first click shows where the webview starts in the window (32 points below the
  content's top). The later actions run in this webview is recorded below (t-5301).
- The gesture proof in the desktop app's own webview, Windows (2026-12-01, t-560): the 15 checks of `scripts/e2e-plugin-gesture.mjs`
  inside `apps/desktop` (Tauri 2, WebView2 runtime 158.0.4370.45 on Windows 11 Pro 10.0.26300), passed in 14 of 16 runs; activation
  lasted 5.07–5.10 s. The app was a local debug build under its own identifier (`TAURI_CONFIG={"identifier":"dev.agora.desktop.t560"}`),
  so it had a profile and settings of its own and opened no saved hub, started with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=
  "--remote-debugging-port=<port> --remote-debugging-address=127.0.0.1 --disable-features=CalculateNativeWinOcclusion"`; the script
  attached with `--cdp http://127.0.0.1:<port>`, took over the window's page and gave its input through the DevTools protocol, the path
  Playwright's Chromium is driven by in CI, not the operating system's (unlike the Mac run). The actions script was later run here with
  the operating system's own input (t-5302, below); this check's own native run is not established. One condition: without that last flag, WebView2 treats the window as hidden whenever other
  windows cover it, and slows the frame's timer (in the one run without it, activation seemed to last 11.9 s, the key's then never ran
  out, and the app's window closed during the run, for a reason not known); with it, the messages printed said the page was visible. The two runs that failed were the first two after the app first started, on one check (a click
  elsewhere giving the window activation while the frame is inert and unfocused); the 14 runs after, three with a freshly started app,
  passed every check, and the failure was not seen again, so its cause is not known. The actions script in this webview: t-5302, below.
- The gesture proof in the desktop app's own webview, Linux (2026-12-01, t-318): the 15 checks of `scripts/e2e-plugin-gesture.mjs`
  inside `apps/desktop` (Tauri 2, the system WebKitGTK 2.52.6 on Ubuntu 26.04, `Version/60.5 Safari/605.1.15`) passed in three runs out
  of three under the hub's frame policy, activation about 5.04–5.10 s. That policy names the page's own origin beside `'self'` in
  `script-src` and `style-src` since this run: before, this WebKitGTK read `'self'` of the sandboxed frame (its origin is opaque) as
  matching nothing, refused the frame's own script (as the real `plugin-frame.js`), and no plugin ran in this webview at all (0 ticks,
  14 of 15 failed; every other directive taken away one at a time changed nothing). Playwright's WebKit, which CI runs, matches `'self'`
  to the page's address and passed either way. The driver was local and not committed, as on the Mac: a build of the app that opens the
  test page first (`AGORA_GESTURE_URL`), run on a display of its own (Xvfb, 1400x1000, no window manager), with clicks and keys given
  through XTest (`xdotool` without `--window`), the path the X server delivers real input on, so WebKitGTK took them as the person's; the
  page posted what it observed to the test's server; the webview starts 27 pixels below the window's top (the app's menu bar).
- The actions script in the desktop app's own webview, Linux (2026-12-09, t-5274): every check of `scripts/e2e-plugin-actions.mjs` (its
  plugin, grants and layout, read from the script itself) inside `apps/desktop` (Tauri 2, the system WebKitGTK 2.52.6 on Ubuntu 26.04)
  passed in four runs out of four, on main c2cf5efc2's window under the hub's page policies. The driver was local and not committed: a
  build of the app that opens the test page (`AGORA_E2E_URL`) with the window's navigation gate lifted for it, so the shipped gate
  (the hub's page through the tunnel) was not exercised; WebKitGTK's setting that writes the page's console (its frames' too) to
  stdout, where the plugin's lines were read; a display of its own (Xvfb, 1400x1000, no window manager) with clicks and keys through
  XTest (`xdotool` without `--window`). A same-origin script the test server added to the window's page seeded storage as the
  script's init script does, reported the window's state (panes, focus, inert, where the frame and the palette row are) and added the
  script's stand-in dialog (a bare `role="dialog"`, not one of the window's own dialogs); it ran nothing as a gesture. One change from
  the Playwright run: the palette's row was brought into view by typing its words, where Playwright's click scrolls to it. Red: with
  the window's activation check removed (`windowActivated()` out of `inTurn`), the new expired-activation case failed in this webview
  and in Playwright's Chromium and WebKit (the action was taken), while the script without that case passed in both of Playwright's
  engines; with the whole turn check removed, the timer's action, the same click's second action and the expired case failed.

  | Case | Expected | WebKitGTK (app) | Chromium, WebKit (Playwright) |
  |---|---|---|---|
  | An action from a timer, no input | `no-gesture`, nothing moves | as expected, 4/4 | as expected |
  | A click in the frame | taken: a pane beside, keyboard on it, frame inert | as expected | as expected |
  | A second action in the same click | `no-gesture` | as expected | as expected |
  | Not allowed; an id over its bound | `not-granted`; `too-long`, frame not stopped | as expected | as expected |
  | In use and focused, activation run out (7 s, no input) | `no-gesture`, nothing moves | as expected | as expected |
  | A dialog of the window open | `busy`, nothing moves | as expected | as expected |
  | Open of a panel already shown | taken, brought to the front, none added | as expected | as expected |
  | A prepared slash command; a window that cannot type | `bad-text`; `unavailable` | as expected | as expected |
  | The plugin's command from the palette | one action, frame not put in use | as expected | as expected |
- The actions script in the desktop app's own webview, macOS (2026-12-09, t-5301): 25 assertions passed in each of two runs on
  `a5486e597`, using Tauri 2 and WKWebView 22625.2.8.11.9 on macOS 27.2.1 (arm64). The scratch app had its own identifier and
  connected to a loopback fixture through the app's pinned TLS tunnel and normal navigation policy. It gave the test window
  mouse-down and mouse-up events through `NSWindow sendEvent:`. A separate input control observed a trusted active pointer event
  in the desktop page. The driver opened the palette with the visible search button. The fixture seeded the script's plugin and
  layout, reported panel and focus state, and supplied the script's stand-in dialog. The run kept the display awake while the
  screen was unlocked.

  | Case | WKWebView (desktop app, 2/2 runs) |
  |---|---|
  | Timer without input | `no-gesture`, one pane |
  | First action from a frame click | Taken, second pane drawn and focused, frame inert |
  | Second action from the same click | `no-gesture` |
  | Missing grant and oversized id | `not-granted` and `too-long`, frame still running |
  | Activation expired after 7 s with the frame focused | `no-gesture`, two panes, frame still in use |
  | Window dialog open | `busy`, same layout |
  | Open a panel already shown | Taken with no extra pane |
  | Prepared slash command and a window that cannot type | `bad-text` and `unavailable` |
  | Plugin command from the palette | Taken with the main frame inert |

  Red (2026-12-10, t-5301, the same app, webview, macOS and input): with the window's activation check removed (`windowActivated()` out
  of `inTurn`, checked in the served bundle's compiled `inTurn`), the expired-activation case failed in this webview in two runs out of
  two: the action was taken (`ok`), and the frame was no longer the focused one in use; the other 23 assertions passed. The unchanged
  bundle passed all 25 in two runs between them. Two lessons for a native driver on a Mac, both on the driver's side: an app started
  with `open -n` while another app is in front is not brought forward, so its window is not key and AppKit's clicks are refused (bring
  it forward with `open -a` once it has loaded; that is window focus, not the page's activation); and after the app panics, its next
  start waits on AppKit's "reopen windows?" alert until the app's own `ApplePersistenceIgnoreState` is set.
- Status and notices in the desktop app's own webview, macOS (2026-12-11, t-2322): 20 assertions passed in each of two runs, one in
  each theme. The window was main `584ff3969`, shown by t-5301's scratch app (the same WKWebView, pinned TLS tunnel and
  `NSWindow sendEvent:` input) with the window in front and focused. The plugins, grants and four-pane layout were
  `scripts/e2e-plugin-presentation.mjs`'s. Its first plugin asked for a notice every 2.5 s and rested 31 s after each one shown, so
  the driver needed no way into the frame.

  | Case | WKWebView (desktop app, 2/2 runs) |
  |---|---|
  | Status, unsafe and oversized text from each plugin | `ok`, `bad-text`, `too-long` |
  | A notice without the grant | `not-granted` |
  | Four plugins with segments | three shown, with the marker |
  | A notice while the demo data's approval card is visible (1710 pt wide) | `busy`, nothing shown |
  | A notice with focus on the window's Search button | shown, polite live region, focus stays on Search |
  | Dismiss by a native click | the notice goes |
  | A notice while a dialog of the window is open; after it closes | `busy` and nothing shown; then shown |
  | The first plugin's pane closed by a native click | its segment goes, the fourth comes in |
- The actions script in the desktop app's own webview, Windows (2026-12-09, t-5302): every check of `scripts/e2e-plugin-actions.mjs`
  (25 assertions: its plugin, grants and layout, read from the script itself) inside `apps/desktop` (Tauri 2, WebView2 158.0.4370.61 on
  Windows 11 Pro 10.0.26300) passed in three runs out of three on main `67581ab72`'s window under the hub's page policies, one of them the
  first start of a fresh profile. The driver was local and not committed:
  - **The app.** A debug build under its own identifier (`TAURI_CONFIG={"identifier":"dev.agora.desktop.t5302"}`) opened the test page
    (`AGORA_E2E_URL`), with the window's navigation gate lifted for that origin only. It started with the remote-debugging and
    `--disable-features=CalculateNativeWinOcclusion` arguments of t-560.
  - **The input.** Every click and key went through the operating system's own input (`SendInput`), not the DevTools protocol, to the
    window found by the process the driver started.
  - **The DevTools connection.** It only read the page's and its frames' console and the window's state (`Runtime.evaluate` with no
    user gesture), and added the script's stand-in dialog where the script does.
  - **The window's state.** A same-origin script the test server put first in the window's page seeded storage, as the script's init
    script does, and reported the trusted pointer-downs the window saw. The server held the page until the console was read, so the
    timer's answer was not missed.
  - **Outside input.** A system-wide mouse hook marked any run with a hardware click as not counting. Runs on WHITE's desk saw the
    person's own clicks and are not in the table. Such runs belong on a machine nobody is using.

  Two lessons for a native driver, both on the driver's side, not the window's:
  - Click the palette's row only once it stops moving. The palette opens with a transition; a row measured too early is clicked where
    it is no longer, and the command never runs. Playwright's click waits for that itself.
  - Give each click its position inside the event (absolute coordinates), not with a cursor move before it. A mouse moved in between
    then shifts the click.

  Red: with the window's activation check removed (`windowActivated()` out of `inTurn`, checked in the served bundle's
  compiled `inTurn`), the expired-activation case failed in this webview: the action was taken. Not established with the operating system's input:
  the gesture script's "click elsewhere" check. It passed in three runs, but the person's clicks reached the window in each of them.

  | Case | Expected | WebView2 (app, 3/3, SendInput) |
  |---|---|---|
  | An action from a timer, no input | `no-gesture`, nothing moves | as expected |
  | A click in the frame | taken: a pane beside, keyboard on it, frame inert | as expected |
  | A second action in the same click | `no-gesture` | as expected |
  | Not allowed; an id over its bound | `not-granted`; `too-long`, frame not stopped | as expected |
  | In use and focused, activation run out (7 s, no input) | `no-gesture`, nothing moves | as expected; red: taken |
  | A dialog of the window open | `busy`, nothing moves | as expected |
  | Open of a panel already shown | taken, brought to the front, none added | as expected |
  | A prepared slash command; a window that cannot type | `bad-text`; `unavailable` | as expected |
  | The plugin's command from the palette | one action, frame not put in use | as expected |
- Terminal links in the Linux desktop app (2026-12-15, t-6678): three runs passed on blackview (Ubuntu 26.04.1,
  WebKitGTK 2.52.6). The signed desktop 0.3.76 DEB ran from an extracted package with a fresh profile for each run. Its
  pinned TLS tunnel and normal navigation policy served the web window from `9018366df` under the hub's page policies.
  The terminal link case from `scripts/e2e-plugin-actions.mjs` used XTest mouse and keyboard input on an isolated Xvfb
  display. Two dark runs and one light run showed the plugin hint and dotted underline on `AB-1` and the HTTPS hint on
  the overlapping match in the URL. The open decision kept the panel closed. One click after closing the decision
  opened only the declared panel and left its frame inert. The frame drew one `AB-1` / `ticket` delivery and
  `no-gesture` for its attempted action. That app was older than the tunnel's `Sec-Fetch-Site` rule (0.3.88, next item).
- Terminal links in the macOS desktop app (2026-12-22, t-6678): the same case passed in three runs out of three (two dark, one
  light) and a control without the grant (no hint, a click opens nothing, the HTTPS hint still shows), in `apps/desktop` (Tauri 2,
  the system WKWebView, WebKit 22625.2.8.11.9 on macOS 27.2.1, Apple silicon) through its pinned TLS tunnel to a scratch hub,
  screen unlocked and the window in front; every input event the page saw was trusted. **It found that no plugin ran in the app:** the
  frame's origin is opaque, so WebKit asks for `plugin-frame.js` as `cross-site`, and since 0.3.88 the tunnel answered 403 (ADR-0194's
  rule); before the fix the panel opened empty at the same step in every run. The driver was local and not committed: a release
  build under its own identifier that hands `NSEvent`s to its own window (mouse moves through the web view's tracking areas) and gives
  WebKit a fixed WebCrypto key, as its scratch home has no keychain.
- The same fault on Linux (2026-12-22, t-6678, gmktec): a stand-in, not the app. The system's WebKitGTK 2.52.6, the library the app draws
  with, on an Xvfb display loaded `apps/web/public/plugin-frame.html` in a sandboxed frame from a local server with the hub's policies. It
  asked for `plugin-frame.js` as `cross-site`, `no-cors`, `script`, which the tunnel of 0.3.88 to 0.3.93 refuses. With that refusal the
  loader did not run, without it it did. So the panels were empty in the Linux app too, and the request is the one the mended tunnel takes.
- Terminal links in the Windows desktop app (2026-12-24, t-6678): three of three passed on WHITE (Windows build 26300,
  WebView2 159.0.4402.78, two dark and one light). Each run used a fresh profile, a private Tauri build from `52d34eba8`
  and its pinned TLS tunnel to a scratch hub built from `477c82051` with the version set to 0.3.98.
  The local driver sent Windows character and mouse messages to the app's own renderer on a hidden desktop. WebView2
  reported both presses as trusted. The driver filtered spurious `mouseleave` events whose coordinates still hit the
  terminal. A physical pointer in a visible window was not tested.
  Hover showed the Tickets hint and dotted underline on `AB-1`. HTTPS won over the overlapping `AB-2`. An open decision
  blocked the first click. After dismissal one click opened only the declared side panel, delivered `AB-1` / `ticket` once
  and left the frame inert. Its attempt to open another panel returned `no-gesture`. The driver observed the test frame's
  status requests for both results. Without the link grant, the plugin hint and panel stayed absent and the HTTPS hint remained.
- Reload on save in a real browser (`scripts/screenshots-plugin-reload.mjs`, headless Chromium under the hub's headers per path, the
  file picker stood in for): a plugin loaded through the picker is listed as watched, a changed package that passes starts a new frame
  that draws the new version and is inert, and one that fails keeps the running frame with the reason above it; screenshots
  `docs/screenshots/plugin-reload-dialog-{dark,light}.png` and `plugin-reload-refused-{dark,light}.png`.
- Catalog: the signature check against keys and signatures made in the test and by `ssh-keygen` itself (`src/sshsig.rs`,
  `tests/plugin_catalog.rs`): a good index kept and listed only while on; a bad signature, another key, another namespace, no signature, a
  lower serial (also after pinning the key again, and from an update that saves late), the same serial with other bytes, a redirect, an
  index or archive too large or too slow change nothing; a reserved field in a signature is refused; a tampered archive (hash), a wrong
  size, a manifest that asks for more than its entry or installs under another id is never installed; an upgrade's capability changes, never a downgrade; a
  new key forgets what the old one verified; a yes that comes after the switch, the key, the entry or the installed version moved keeps
  nothing; every step an audit row. Over real sockets, every person lists the catalog only while it is on
  and a request naming a node is refused (`tests/plugins.rs`); the whole procedure with `ssh-keygen` and the real command line, including
  the question, `--yes`, the order of an upgrade's lines and escaped terminal output (`crates/agora/tests/hub_cli.rs`); golden fixtures
  (`schema/fixtures/plugin-catalog/`); the window's list, read only, with the owner's command (`catalog.test.ts`, `hubDialog.test.tsx`).
- Real hub (`scripts/e2e-plugin-hub.mjs`, headless Chromium with a real hub and node): the owner installs the sample plugin; the window lists
  it as the hub's without Remove and draws none of its panes until the person shows it; then it draws the real agents, and after a reload
  it is drawn with the grant the hub kept (nothing in this browser's storage); once the owner removes it, the next load drops it. Then the
  catalog: an index signed with `ssh-keygen -Y sign` is served on this machine, the owner pins the key, turns the catalog on and fetches
  it, the dialog lists the plugin read only with the owner's command (`SHOT_DIR` keeps `plugin-catalog-dark.png` and `-light.png`, as in
  `screens/`), and once the owner installs it from the catalog the window lists it as the hub's and the catalog has nothing more.
- Visual: `plugin-desktop-dark` and `plugin-desktop-light` (`scripts/visual-regression.mjs`, under the hub's headers per path).
