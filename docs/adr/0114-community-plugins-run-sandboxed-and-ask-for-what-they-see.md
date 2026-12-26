# 0114. Community plugins run sandboxed in the window and ask for what they see
Status: Accepted
Date: 2026-11-25

Accepted: 2026-11-25 (the maintainer, in the merger chat, chose "Sandboxed" for decision 1, the trade-off). The open questions were not answered; the proposed answers stand.
Amended: 2026-11-26 (Amendment A below: the frame is a page the hub serves under its own header policy).
Amendment C (P3, a status-line segment and notices the host draws): Accepted 2026-12-05, below.

Answers ADR-0068's open question on custom panels ("the contract first, the loader later, or a plugin system now?"). Touches
ADR-0020 and ADR-0028 (approvals are signed by a device key in the window), ADR-0048 (the desktop app), ADR-0097 (Proposed: the hub
serves the window's code), the hub's page policy (`crates/agora-hub/src/web.rs`) and the threat model (new T63). The themes half
is ADR-0113.

## Context

The maintainer wants community plugins next to community themes, as the most extensible agent workspaces have.

**What a comparable agent workspace does (research of 2026-11-25, sources in the PR).**
- **The terminal app:** plugins are programs in any language that call the product's whole command line and socket API. In its
  own words they "run as your user" and it "does not review or sandbox plugin code". Its marketplace indexes any GitHub
  repository with its plugin topic and says it is not reviewed.
- **The desktop app:** "mods" are JavaScript that can run programs, fetch URLs, read files and "run programs on connected
  machines", with no permission prompt. Its security page calls them "trusted JavaScript".

**What others do.**
- **The isolation-and-permissions end:**
  - **Zellij:** WASM plugins with 17 named permissions, asked of the person and remembered.
  - **Zed:** WASM extensions with capabilities and a reviewed registry; its incidents were in unpacking, not in the sandbox.
- **The no-sandbox end:**
  - **VS Code:** extensions have the editor's full rights. The marketplace scans, but self-spreading credential stealers have
    still got through (GlassWorm, 2025–2026).
  - **Obsidian:** plugins also have full rights, behind a restricted mode on by default and review for popular plugins.

**What is different here.**
- **The window holds the person's signing key.** It is a non-extractable WebCrypto key (ADR-0028), but any code running in the
  window's origin can sign with it:
  - approvals, including skip-permission ones;
  - grants for signed commands;
  - endorsements of new devices (ADR-0097).

  So code in the window can say yes for the person on every machine.
- **Agents run code on those machines.** A plugin that could send a prompt to an agent in a mode that skips permissions could run
  code there.
- **Terminal bytes are not redacted** (only chat text is, ADR-0089), so a plugin that reads terminals and also reaches the
  network can carry secrets away.
- **The panel registry does not exist yet** (ADR-0068 rung 3): panels are a fixed list (`layout.md`), so there is nothing for a
  plugin to plug into today.

## Decision

1. **The trade-off: sandboxed plugins, not trusted code.** Plugins get less power than that product's mods: no programs, no files, no
   network at first, no signing, ever. In exchange, installing one cannot hand anyone the person's machines.
   - We recommend this because of the key in the window and the agents on the nodes.
   - A trusted, unsandboxed mode is listed as an alternative and rejected. The power such mods have on a machine already
     exists here as agents, manifests and adapters (`docs/architecture.md#integration-levels`), which run on the node under its policy.
2. **Where plugins run: in the web window (and the desktop app, which loads it), as panels, each in a sandboxed frame.**
   - **The frame:**
     - It is `sandbox="allow-scripts"` and never `allow-same-origin`. So it has an opaque origin and cannot reach the window's
       storage, its IndexedDB key, its cookies or its connection to the hub.
     - It has no `allow-forms`, `allow-popups`, `allow-modals`, `allow-top-navigation` or `allow-downloads`.
   - **The frame's page (Amendment A):** one page the hub serves beside the window's files (`/plugin-frame.html`), under a
     header policy of its own, never a page the window makes:
     - `sandbox allow-scripts; default-src 'none'; script-src 'self' blob:; style-src 'self' blob: 'unsafe-inline'; img-src blob:
       data:; font-src blob:; connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'; webrtc 'block';
       frame-ancestors 'self'`, with `X-Frame-Options: SAMEORIGIN`.
     - The `sandbox` directive keeps the page opaque even when it is opened on its own.
     - No connection to any other origin: no fetch, WebSocket, image, font or page from anywhere else, and no WebRTC (the loader takes
       its constructors away before the plugin runs, as not every engine enforces `webrtc 'block'`). Towards the hub itself it can
       only make credential-less GET requests for the hub's own paths (a script, a stylesheet, its own frame going to a hub page),
       whose answers it cannot read.
     - It runs only the window's loader (`/plugin-frame.js`).
   - **Loading:** the frame is built from the plugin's checked files (decision 5). The window sends the bytes to its own frame by
     message; the loader makes every file a blob inside the frame's opaque origin and runs the entry. Nothing is loaded from a
     plugin's URL.
   - **The window's policy** is not loosened: it gains only `frame-src 'self'`, and every other page of the hub still refuses to be
     framed (`X-Frame-Options: DENY`, `frame-ancestors 'none'`).
   - **The desktop app:** its webview grants the hub's page nothing (ADR-0048 decision 2), so a frame inside it has nothing to
     reach either. (ADR-0048 Amendment A, Accepted 2026-11-26, grants the hub's top frame one command that asks for a notification; a
     plugin's opaque frame still reaches nothing.)
3. **The interface: a small, versioned message set over `postMessage`, and capabilities the person grants.**
   - **Messages:** the host accepts only messages from its own frames, of known types, within size limits, at a bounded rate.
   - **Capabilities (rung 1), each read-only and scoped to what the person can already see:**
     - `agents.read`: names, kinds, states, machine, project
     - `usage.read`
     - `tasks.read`
     - `changes.read`: file lists and diffs of the bound agent
     - `chat.read`: the bound agent's conversation as the window shows it, already redacted
     - `theme.read`: tokens, so a plugin matches the theme
     - `pane.context`: what the pane is bound to
   - **Granting:** the manifest declares the capabilities, the install screen lists them in plain words, and the person grants
     them per plugin.
   - **Updates:** a plugin version that asks for more needs a new grant.
   - **Not in rung 1, and each needs an amendment to this ADR when wanted:**
     - **Terminal reading:** never together with any network capability.
     - **Actions:** UI actions (open a pane, focus an agent, copy through the host) and requests the person completes in host UI
       (for example a prepared prompt they read and send themselves).
     - **Network:** to declared hosts only, shown at install, and never with `chat.read` or terminal reading.
   - **Never, in any rung:**
     - signing anything, or reaching approvals, grants, endorsements or devices;
     - secrets;
     - typing into a terminal;
     - starting, stopping or prompting agents on its own;
     - changing settings, policy, themes or other plugins.
4. **The host draws the frame, and nothing can draw over it.**
   - **Header:** every plugin panel has a header drawn by the window with the plugin's name and a "plugin" marker. Themes cannot
     restyle the marker (ADR-0113 decision 3), and the plugin cannot reach it.
   - **Containment:**
     - A plugin draws only inside its pane.
     - It opens no overlays, dialogs or notifications in rung 1.
     - The approvals area, the "needs you" list and the sign-in screens never host plugin content.
   - **Safe mode:** a key that no plugin, theme or keybinding can rebind, and a `?safe` address, open the window with no plugins
     and the built-in theme.
5. **The package.**
   - **Contents:** a plugin is one archive holding a manifest `agora-plugin.json` (id, name, version, author, licence, minimum
     Agora version, panels, capabilities, entry file) and its files, each listed with its SHA-256.
   - **Limits:** the whole archive is at most 2 MiB.
   - **No remote code:** everything a plugin runs is in the archive.
   - **Unpacking:** done in memory against the list: no paths, no links, nothing outside the list (the Zed unpacking CVEs).
6. **Installing and keeping plugins.**
   - **Who installs:** the hub's owner installs a plugin for the hub (`agora hub plugin add FILE`, or from the catalog,
     decision 7).
   - **Storage:** the hub keeps the archive as opaque data, checks the manifest and hashes, never runs it, and gives it to
     windows.
   - **Use:** each person chooses whether to show it and grants its capabilities. Grants are kept per person.
   - **Removal:** removing a plugin removes it from every window at its next load.
   - **Schema:** storing and listing plugins and keeping grants needs new schema messages, added append-only.
   - **Development:** loading a plugin from a local file into one browser only, with a "development" marker, works without the
     hub.
7. **A reviewed community catalog,** off until the owner turns it on.
   - **Where plugins live:** a public repository of plugin archives, separate from themes.
   - **Review:**
     - Every addition and every update is reviewed.
     - A licence is required, and minified or obfuscated code is refused.
     - CI checks the manifest, sizes, hashes and the capabilities against what the description says.
   - **Signing:** each release is signed with the catalog's key, and the hub checks that signature before it offers an install
     or update.
   - **Fetching and updates:** the hub fetches the catalog on the owner's command, as for themes (ADR-0113). An update is never
     automatic: the owner sees what changed, capabilities first.
8. **Other clients and the node.**
   - **Terminal client:** no plugins (it has no web frame). A plugin panel shows its name and "open in the window".
   - **Phone layout:** the same placeholder in rung 1.
   - **Node:** no plugin runtime. Extending what runs on a machine stays agents-as-data (manifests, ACP, adapters). Automations
     that run on events (event hooks in that product's plugins) would run code on a machine and need their own ADR.
9. **Threat model: new row T63.**
   - **What a plugin may see:** the read-only, granted, already-redacted views above.
   - **Isolation:** the frame's opaque origin and no network keep it from the key, the hub connection and outside servers. The
     host-drawn marker and the safe mode keep it from posing as the window.
   - **Residuals:**
     - A plugin can show misleading content inside its own pane.
     - DNS prefetch hints are not covered by every browser's page policy.
     - A compromised hub can already serve any code to the window (ADR-0097), and plugins do not change that.
     - The catalog's key is a new key to protect.

## Alternatives considered

- **Trusted plugins with full rights** (that product's mods, VS Code, Obsidian): the most power and the easiest to write. Rejected: one
  bad or hijacked plugin could sign approvals and run code on every machine. Review and scanning have not stopped this
  elsewhere.
- **WASM plugins with a declarative UI** (Zellij, Zed): strong isolation and a clear capability model. A sandboxed frame gives the
  same isolation in a browser with no runtime to ship. Plugin authors also write ordinary HTML and JavaScript, and the browser
  already enforces the policy. WASM stays an option for node-side automation (decision 8).
- **Plugins in the terminal client:** no shared runtime that would keep them out of the key and the files; later, if wanted.
- **No plugins, only the panel registry for built-in panels:** safest. It misses the community the maintainer asked for.

## Build order

1. **The panel registry** (ADR-0068 rung 3): built-in panels move onto it. Plugins need it. Done: `docs/ux/layout.md`, "The
   panel registry (rung 3)".
2. **The sandbox host:** the frame, the page policy, the message set with the read capabilities, the host-drawn header, safe
   mode, and local development loading. Done: `docs/ux/plugins.md`.
3. **Storage on the hub,** install and remove, and per-person grants (schema messages, fixtures). Done: `docs/ux/plugins.md`, "Plugins installed on the hub". This narrows ADR-0049's "viewers have no commands" for one case: a viewer may set and remove their own plugin grants (hub only; nothing reaches a node).
4. **The catalog:** repository, review rules, signatures, `agora hub plugin` commands. Done on the hub's side: `docs/ux/plugins.md`, "The
   community catalog" (`agora hub plugins key set|on|off|status|update|install|upgrade`; the index signed with `ssh-keygen -Y sign` and
   checked under the key the owner pinned, a serial against going back, an archive installed only when it is exactly the signed entry,
   the owner asked first; windows list it read only with `PluginCatalogList`; threat-model row T68). The catalog's repository, its CI
   and its key are the maintainer's to make, by the procedure on that page.
5. **Further capabilities,** each by amendment.

## Verification

- **From inside a plugin frame, each of these fails:**
  - `indexedDB.open`, `localStorage`, `document.cookie`;
  - `fetch` to the hub and to an outside host, `new WebSocket` to both, an image or font from an outside host;
  - navigating the top window, `window.open`, a form post;
  - reading `parent.document`;
  - `postMessage` of an unknown type or an oversized message (ignored and counted; since build step 2 the frame is stopped too).
- **Grants:** a capability not granted answers "not granted". A version that adds a capability is held until granted.
- **Containment:**
  - In a screenshot test the plugin header is drawn above the frame, and the frame cannot cover it or the approvals area.
  - `?safe` and the safe-mode key load no plugin and the built-in theme.
- **Packaging:** an archive with a path, a link, a file not in the list, a wrong hash or over 2 MiB is refused whole.
- **Catalog:** an update with an invalid signature is not offered.
- **Desktop:** the same frame tests pass in the desktop app's webview on Linux, macOS and Windows.

## Open questions

- **Should members install plugins** for themselves, or only the owner for the hub? Proposed: only the owner in rung 3.
- **Which UI actions should come first** (decision 3)? Proposed: open a pane and focus an agent.
- **Should a plugin panel be allowed in a theme pack's layout** before the plugin is installed? Proposed: yes, as the "unknown
  panel" placeholder (ADR-0113 decision 5).
- **Node-side automations on events:** a separate ADR when wanted.

## Amendment A (accepted by the maintainer 2026-11-26, in the merger chat): the frame is a page the hub serves under its own header policy; the window's policy is not loosened

Accepted: 2026-11-26 (the maintainer, in the merger chat, chose the hub-served frame page over loosening the window's `script-src`).
Decision 2 is worded with it.

**Why.** Found while building step 2, in Chromium 156:

- **The window's policy stacks on a blob frame.** A frame whose page is a blob the window made keeps the window's page policy as well as
  its own (local-scheme pages inherit their maker's policy container). The window has no `script-src`, so `default-src 'self'` governs
  scripts in the frame, while the frame allowed scripts only from `blob:`: no script could run in it. Making it run would have meant
  `blob:` in the window's own `script-src`.
- **An opaque frame cannot load the window's blobs.** A script blob the window made is refused in an opaque frame ("Not allowed to load
  local resource": blob addresses are partitioned by origin), so the plugin's files could not be blobs of the window's either.

**Decided.**

1. **The frame's page is served by the hub** at `/plugin-frame.html`, from the web app's files, with headers of its own: the policy in
   decision 2 (with `sandbox allow-scripts`, so the page is opaque even on its own, `webrtc 'block'` and `frame-ancestors 'self'`) and
   `X-Frame-Options: SAMEORIGIN`. A page from the network keeps only its own policy, so the window's does not stack on it.
2. **The window's loader** (`/plugin-frame.js`) is the one script of that page. The window sends the plugin's checked files to that
   frame only, by message; the loader makes them into blobs inside the frame's opaque origin and runs the entry.
3. **The window's policy** gains only `frame-src 'self'` (it was to gain `frame-src blob:`). Every other path of the hub keeps today's
   headers exactly, `X-Frame-Options: DENY` and `frame-ancestors 'none'` included, so the frame page is the only page that can be
   framed, and only by the hub's own pages. `web.rs` tests the headers of each path.

**What it costs.** `script-src 'self'` in the frame page also allows the hub's other scripts there; they run in the frame's opaque
origin with no connections, like the plugin. `'self'` in `script-src` and `style-src`, and `frame-src 'self'` in the window, let the
frame make credential-less GET requests for the hub's own paths, whose answers it cannot read. A frame can navigate itself only to the hub's own pages (`frame-src 'self'`), which refuse to
be framed. The frame page is one more file the hub serves with headers of its own.

**Evidence.** `scripts/e2e-plugin-sandbox.mjs` runs every check of the Verification list under the hub's headers per path (read from
`web.rs`), the frame page opened on its own included; the real hub binary serves the same headers and the sample plugin draws in it.

## Amendment B (Accepted, 2026-11-27): plugins can act: open their panels, show an agent, prepare a prompt, add commands the person can give keys

Accepted: 2026-11-27 (maintainer approval in chat). The user-gesture check in the build order gates the action capabilities.

Origin: roadmap M5.4 (steps P1 and P2) and the gap review of 2026-11-26 (`docs/reviews/2026-11-26-architecture-gap-review.md`, section
4, "The capability gap"). Decision 3 lists actions as "not in rung 1", each needing an amendment, and the open question "Which UI actions
should come first?" proposed opening a pane and focusing an agent.

### Context

- **Rung 1 only reads.** A plugin can show something but cannot do anything. Extension systems elsewhere run actions, add commands to
  the palette and bind keys. Without some of that, few people will write plugins.
- **What does not move.** Decision 3's "never" list stays whole: no signing, no answering a request, no typing into a terminal, no
  starting, stopping or prompting an agent on its own, no settings, themes or other plugins. Decision 4 stays too: the window draws, a
  plugin draws only inside its pane, and safe mode has a key no one can rebind.
- **What exists to build on:**
  - the frame is `inert` until the person clicks into it, and inert again once they click or move the focus elsewhere (`plugins.md`,
    "The focus is the person's");
  - one message filter with exact fields, a rate and a stop (`plugins/protocol.ts`);
  - grants per capability, with a held version when one asks for more (`plugins/grants.ts`);
  - commands as data, a keybindings file, `FIXED_KEYS`, `NEVER_COMMAND`, and unknown commands kept and inert (#1224,
    `apps/web/src/keys/`, `keybindings.md`).
- **The hard part is telling the person's gesture from the plugin's.** The window's loader runs in the plugin's own realm, so anything
  the frame says about a click can be forged. The window must decide from what it observes itself.
- **A prepared prompt is close to "prompting an agent".** An agent that acts without asking runs code on its machine (Context, above). So
  the person must read the text, and only the person sends it.

### Decision

**B1. Four new capabilities, granted like the rung-1 ones.**

| Capability | What it lets the plugin do | The install screen says (`plugin-cap-*`) |
| --- | --- | --- |
| `pane.open` | open one of its own panels in a pane beside its own | "Open its own panels beside this one" |
| `agent.focus` | bring an agent the person can see to the front | "Show you an agent" |
| `prompt.prepare` | write a prompt into a chat agent's message box, for the person to read and send | "Write a message for you to read and send. It never sends one." |
| `commands.add` | list its commands in the command palette, where the person can give them keys | "Add its commands to the command palette" |

- **Declared** in the manifest's `capabilities`, as today. `commands.add` also needs the manifest's `commands` list (B6); one without
  the other refuses the package.
- **Granted** in the same screen and the same record (`seen`, `granted`), none by default. The screen lists what a plugin can see,
  then what it can do, under **What it can do**; under `commands.add` it lists the commands by name. The plugin's own words are shown
  as text, never as the window's. **What it can see** in the Plugins list becomes **What it can see and do**.
- **A version that asks for one of these** is held until the person looks again (the existing rule). A version that only changes its
  command list keeps its grant: a command does nothing until the person picks it or gives it a key.
- **Still not added:** copy through the host, terminal reading, network, overlays and notifications (P3), events (P5).

**B2. The messages.** Still version 1: new types are added, no existing type changes.

| From | Type | Fields | |
| --- | --- | --- | --- |
| frame | `open` | `id`, `panel`, `agent` | `panel`: one of its own panel ids; `agent`: an agent id or `null` |
| frame | `focus` | `id`, `agent` | |
| frame | `prepare` | `id`, `agent`, `text` | |
| window | `result` | `id`, `ok`, `data` or `error` | as today; `data` is `null` for an action |
| window | `command` | `command` | the plugin's own command id (B6) |

- **Refusals** (stable codes, in `error`, never words):
  - `not-granted`: the capability was not allowed (as today);
  - `no-gesture`: not during the person's turn with this frame (B3);
  - `busy`: the approvals area, a dialog or a Review has the window (B4), or the message box already holds text (B5);
  - `unavailable`: no such panel, an agent the person cannot see or that cannot take a prompt here (an unknown id and a hidden one
    answer the same, so the plugin learns nothing new);
  - `no-room`: the layout is full (32 panes or 6 levels);
  - `bad-text`: text the window will not put in a message box (B5);
  - `too-fast`: over the action rate.
- **Bounds:**
  - `panel` at most 40 characters, `agent` at most 128, `text` at most 4,096 characters.
  - Over a bound is `size`, which stops the frame (as an oversized capability name does today). The loader checks first and rejects
    with `too-long`, so a plugin that uses `agora.prepare` is never stopped for it.
  - The filter's field bound grows from four to five (`open` and `prepare` have five with `agora` and `type`).
  - On top of 20 messages a second: at most one action a second per frame (a burst of two). Over it answers `too-fast`.
- **Safe mode, held, stopped:**
  - In safe mode no plugin runs, so no frame asks and no command is listed; nothing needs a code.
  - A held plugin has no panels, so no frame and no commands.
  - A stopped frame's messages are never read.
- **The loader adds** `agora.open(panel, agentId?)`, `agora.focus(agentId)` and `agora.prepare(agentId, text)`. Each returns a Promise
  that is rejected with an `Error` whose message is the code. `agora.onCommand(fn)` sets the one handler for `command`.
- **Older windows and hubs:**
  - An older window never loads a plugin that asks for these: an unknown capability or manifest field refuses the package, and
    `min_agora` says why in words. The loader is the window's own, so it never sends a type its window does not know.
  - The hub's list of capability names and manifest fields (step 3, #1226, `plugin_package.rs`) grows with the window's.
  - Capabilities and commands are strings inside the package and the grant record. No schema message changes.

**B3. Only during the person's turn.** An `open`, `focus` or `prepare` is taken only during the person's turn with that frame. A turn is
one of two things, both judged from what the window observes, never from the frame's word:

- **In use:**
  - the frame is in use (the person clicked into it or pressed Enter on it, and nothing else since: the window's own `active` state,
    set from its own events);
  - it has the window's focus (`document.activeElement` is the frame);
  - its pane is on screen;
  - and the window has transient user activation (`navigator.userActivation.isActive`).

  A click or a key inside a frame gives the window activation too (HTML's activation notification reaches every ancestor document,
  whatever its origin). While the frame is in use, a click anywhere else in the window makes it inert. So the activation can only come
  from the person's input in that frame, or from the click that put it in use.
- **A command:** the person ran one of the plugin's commands (palette or key), and the window sent `command` to this frame. For 2 s
  after that, the frame may take one action.

The rest:

- **Never** from a timer, a watch's `update`, `load`, or another frame.
- **One gesture, one action.** Every action the window takes moves the focus to a pane of the window's own (B4), so the frame turns
  inert and the next action needs a new click into it. A command's turn allows one action.
- **No "clicked" flag.** No message carries one: the plugin could forge it.
- **To be proven first** (build step 1), in Chromium and WebKit (Playwright's WPE in CI), WebKitGTK and WebView2:
  - a click in an opaque frame gives the window activation;
  - a message sent from a timer with no input finds none.

  An engine without `navigator.userActivation`, or where the proof fails, answers `no-gesture` to every "in use" action: there only
  commands can act. It fails closed.
- **Residual:**
  - Activation lasts a few seconds (about five in Chromium), so an action may come a moment after the click, not only in its handler.
  - Any input into the frame counts as a gesture, the plugin's own scrolling included.

  Both are bounded by one action per gesture, and by what an action can do (B4, B5).

**B4. Where actions land, and the focus.**

- **Not while the person decides.** While the approvals area, the "needs you" list, the attention dialog, a Review, or any dialog of
  the window has the focus or is open, every action answers `busy` and nothing moves. An action never takes the focus from those.
  When an action moves or resizes a pane that shows a request, its answer guard's dwell starts again (T44, `useAnswerGuard`).
- **`pane.open`:**
  - Only one of the plugin's own panels, never a built-in one.
  - It opens in a new pane beside the plugin's pane, as **split right** does, within the layout's limits (`no-room` when full,
    nothing changes).
  - A `tool` panel is bound to `agent`, which must be one the person can see; a `global` panel takes `null`.
  - A pane that already shows that panel with that binding is brought to the front instead.
  - It never replaces or closes a pane.
- **`agent.focus`:**
  - The agent id must be one the plugin's own view holds (`agents.read` or `pane.context`), for an agent the person can see.
  - A pane that follows the selection shows it. Otherwise its pane comes to the front, or it opens in a new pane beside the plugin's.
  - Unlike selecting in the agent list, it never closes a pane (selecting the agent of the pane in focus does) and never opens a tab
    over the plugin's own pane.
- **The keyboard after an action:**
  - The window focuses the pane it showed: the pane itself, never a terminal, a message box or any text field inside it.
  - So keys the person was still typing into the plugin go nowhere that types. They click or press Enter to type there.
- **Nothing over the window:** an action opens no overlay, dialog, toast or notification. The pane bar of a pane a plugin opened is the
  window's, as always.

**B5. A prepared prompt.**

- **Only into a chat agent's message box:**
  - A structured (ACP) agent the person can see and may talk to.
  - A terminal agent answers `unavailable`, since typing into a terminal is "never". So do an ended agent and a viewer's window
    (ADR-0106: no box to type in).
  - Never into an answer to a request, a Review, a reason for a Deny, a terminal, the team chat, a task, a setting or another plugin.
- **Shown where the person can read it.** The agent's pane comes forward as for `agent.focus` (B4), and the focus goes to that pane,
  not into its box.
- **The person's draft is never touched.** A box that already holds text, the person's or a plugin's, answers `busy`.
- **Text the window refuses (`bad-text`):**
  - Control characters other than a new line and a tab.
  - Invisible and direction-changing characters (zero-width, bidi overrides and isolates), as for a plugin's name. The person sees
    exactly what would be sent.
  - A leading `/`: slash commands can switch a mode or end the agent (`/exit`), so a plugin cannot prepare one.
- **Marked:**
  - Above the box the window draws one line: the plugin's name as plain text, the **Plugin** marker (theme floor, ADR-0113), and
    "wrote this. Read it before you send it.", with **Clear**.
  - The line stays until the text is sent or the box is empty.
- **Never sent by itself:**
  - No message sends it. The focus is not moved into the box (B4).
  - Send and Enter work only once the person has put the keyboard in the box themselves, and Send is off for the surface's short
    dwell after the text arrives. So a click or a key already on its way does not send it.
- **An agent that acts without asking** (its Acts-without-asking sign): the line says so in the risk colour. The first Send asks once
  more, in the window's own words: "Send text a plugin wrote to an agent that acts without asking?"
- **Untrusted data.**
  - Once sent, it is the person's prompt like any other. What the agent then does still goes through the node's policy and approvals
    (ADR-0020); a prompt widens nothing.
  - Nothing about it is signed.
  - The draft lives in this window only and is never stored on the hub.

**B6. Commands and keys.**

- **Declared in the manifest:** `commands`, 1 to 16 of `{ id, name, panel? }`.
  - `id`: lower-case letters, digits and `-`, starting with a letter, at most 32. It may not be `request`, `approval`, `approve`,
    `deny` or `allow` (`NEVER_COMMAND` applied to the plugin's own part; the full id starts with `plugin.`, which that pattern does not
    see).
  - `name`: one line of at most 60 characters, no control or invisible characters, shown as text, never as a Fluent key.
  - `panel`: which of its panels receives the command (the first by default).
- **The full id** is `plugin.<plugin id>.<command id>`, like a panel's. No built-in id starts with `plugin.` (a test keeps it so), and
  an id is registered once. So a plugin command cannot shadow a built-in one.
- **No default keys.** The manifest has no `keys` field (an unknown field refuses the package). The person gives keys in **Settings >
  Keyboard**, or in the keybindings file, like any other command.
- **Shown as the plugin's:**
  - In the palette, under **Plugins**, as "⟨plugin name⟩: ⟨command name⟩" with the **Plugin** marker (and **development** where it
    applies). So it never stands alone as the window's own words, an "Allow" included.
  - In Settings > Keyboard, as rows under the plugin's name with the marker.
- **Offered only while its panel is on screen.**
  - The plugin's frame registers the handler while it is drawn, as parts of the window register theirs (`keys/registry.ts`).
  - The command goes to the panel in the focused pane if it shows one, otherwise to the one the person used last. It never goes to a
    frame that is not on screen.
  - With no pane showing it, the command is not offered, and its key does nothing and goes on (as a built-in command that cannot act).
- **Can a command wake an inert frame?** It reaches it, and that is all.
  - `inert` blocks input and focus, not the frame's script, so the frame gets `command`.
  - The window does not put the frame in use and does not focus it.
  - The command's turn allows one action (B3). There is never a hidden frame: no command starts a plugin whose panel is not shown.
- **Keys a plugin command may not take:**
  - The fixed keys (`FIXED_KEYS`): safe mode; Tab, Shift+Tab, Esc, Enter, Space and the arrows (which also press a focused card's
    buttons); a terminal's copy, find and paste; editing text.
  - The keys `palette.open` and `attention.next` have in force (by default Ctrl+K, ⌘K, Ctrl+Shift+K, and N), so the palette and what
    needs you can always be reached.
  - Refused with its reason (`keys-error-plugin-key`) in the file reader and the recorder.
  - The web window has no keys that answer a request (`keybindings.md`, "No command answers a request"). Alt+Y, Alt+N and Alt+A are
    the terminal client's, which has no plugins.
- **Where a key acts is unchanged:**
  - A terminal, a text field, and a plugin frame in use keep their keys. A key pressed inside a frame goes to the frame, not to the
    window's commands.
  - A held key runs a plugin command once (`repeat` is ignored), and `command` goes to one frame at most four times a second.
- **When the plugin goes:**
  - A plugin not shown, held, without `commands.add`, removed for the hub, or in safe mode has no commands in the palette or Settings.
  - Its bindings stay in the file as unknown commands that bind nothing (the existing rule). Settings lists them as "plugin not
    loaded", with **Clear**.
  - **Remove** in the Plugins list also takes its bindings out of the file.
  - In safe mode the keys are the defaults and no plugin runs.

**B7. Threat model.** A new row, numbered when built (T65 to T68 are taken by open pull requests; T69 if none of them moves):

- **The attacks:**
  - A plugin acts without the person: from a timer, a watch update, or a forged "clicked" flag.
  - It moves the layout or the focus under a click or a key meant for a request card (T44), or sends the person's typing into a
    terminal or a message box.
  - It prepares a prompt that the person sends unread to an agent that acts without asking, hides words in it (invisible or bidi
    characters, T46), or prepares a slash command.
  - It overwrites the person's draft.
  - Its command or key poses as the window's ("Allow"), takes the palette's or the safe-mode key, or shadows a built-in command.
  - A command keeps a hidden plugin running.
- **The answers:** B3 to B6.
- **Residuals:**
  - An action may come a few seconds after the person's input in the frame, and any input into the frame counts.
  - A plugin can still write a misleading prompt that a person sends without reading it.
  - A keybindings file shared by someone else can bind a plugin command to a key the person uses, shown as a conflict.

T63 changes with it: "there are no write messages at all" becomes the three actions and their rules.

**B8. What changes in the web window.**

- **`plugins/`:**
  - `capabilities.ts`: the four names and their words.
  - `protocol.ts`: the new types, five fields, the action rate, the codes.
  - `PluginFrame.tsx`: turns, actions, delivering `command`, registering commands while on screen.
  - `package.ts`: the `commands` field and its checks.
  - `PluginsDialog.tsx`: **What it can do**.
- **The loader** (`public/plugin-frame.js`): `agora.open`, `focus`, `prepare` and `onCommand`.
- **The layout** (`layout/engine.ts`, the workspace): open beside the plugin's pane; bring an agent forward without closing a pane;
  focus a pane, not its contents.
- **The chat's message box:** the plugin line, the dwell, the extra question for an agent that acts without asking.
- **`keys/`:** commands added while a plugin is loaded, the reserved keys, `keys-error-plugin-key`, and the rows with the marker.
- **Elsewhere:**
  - the hub's lists (`plugin_package.rs`);
  - `locales/en` and `locales/tr`;
  - `plugins.md`, `keybindings.md` and `threat-model.md` in the pull requests that build each part.

### Build order

1. **The gesture proof:** the real-browser check (B3) in Chromium and WebKit, and in the desktop app's webviews. If it fails, stop and
   amend B3 before anything else.
2. **P1, open and show:** `pane.open` and `agent.focus`, the messages, turns, the focus rule, the grant screen.
3. **P1, prepared prompts:** `prompt.prepare` and the message box's line, dwell and extra question.
4. **P2, commands and keys:** the manifest field, palette and Settings rows, `command`, the reserved keys.
5. **The hub's lists** (after #1226), the threat-model row, the docs, and screenshots in both themes.

### Verification

- **Real browser** (`scripts/e2e-plugin-sandbox.mjs`, Chromium and WebKit):
  - An action sent from a timer, from a watch update, or right after the person clicked elsewhere answers `no-gesture`. One sent on a
    click in the frame is taken; a second one right after it is not.
  - After an action the frame is inert, and the focus is on the pane the window showed, not inside it.
  - With the approvals area or a dialog in focus, every action answers `busy`, and nothing moves.
  - A command run from the palette lets one action through, within 2 s; a command does not put the frame in use or focus it.
- **Unit:**
  - the filter (five fields, sizes, the action rate);
  - grants (held for a new action capability, kept for a changed command list);
  - the package (`commands` without `commands.add` and the reverse, ids, names, 17 commands);
  - `bad-text` cases and a leading `/`, and the draft never overwritten;
  - Send's dwell and the extra question;
  - reserved keys refused, unknown plugin commands kept, Remove taking bindings out, no built-in id starting with `plugin.`.
- **Visual:** the message box with a plugin's text, the palette with a plugin command, Settings > Keyboard with plugin rows; dark and
  light.

### Alternatives considered

- **Trust a "clicked" flag from the frame.** The loader shares the plugin's realm, so the plugin can forge it. Rejected.
- **A window-drawn confirmation for every action.** Safe, but a dialog per click is noise (ADR-0024). Kept only for sending a plugin's
  text to an agent that acts without asking.
- **Let a plugin send a prompt after a confirmation.** That is "prompting an agent", which decision 3 forbids in any rung. Rejected.
- **Commands registered by the frame while it runs.** They could not be reviewed in the catalog or shown on the grant screen. Commands
  are declared in the manifest instead.
- **Default keys in the manifest.** Plugins would take keys from each other and from the person, with conflicts at install. Rejected:
  the person gives the keys.
- **Move the keyboard into what an action shows.** Keys still on their way would land in a terminal or a message box. Rejected.
- **A command that starts its plugin when no panel shows it.** A plugin would run where nothing shows it, against decision 4. Rejected
  for P2.

### Approved defaults

- P1 opens the plugin's own panels. P2 commands apply while a plugin panel is open.
- Keep the extra confirmation when sending prepared text to an agent that skips permission prompts.
- Keep the bounds of 16 commands per plugin, 4,096 characters per prepared prompt and one action per second.
- Where the host lacks usable activation evidence, only its explicit command path can authorize a plugin action.
- Host clipboard actions require a future amendment.

## Amendment C (Accepted 2026-12-05, proposed 2026-12-04): P3, a status-line segment and notices the host draws

Proposed by gmktec/agent-2 for agent-113 (decision K20, 2026-12-03: "plugins: P3 next, its amendment written first"). Accepted (the maintainer, 2026-12-05, to agent-191: "adr lere önerdiğin her şeye katılıyorum", option (a), with both open questions as proposed: a notice names no agent, a mute per plugin;
built after the current M8 work). Roadmap M5.4, step P3.

### Context

- **Rung 1 reads, Amendment B acts on the person's gesture.** A plugin still cannot tell the person anything outside its own pane:
  decision 4 says it "opens no overlays, dialogs or notifications in rung 1", and B1 keeps "overlays and notifications (P3)" out.
- **What people want from it:** a build or a test watcher, a quota or cost meter, a deploy's state; a short value always in view, and a
  word when something they wait for happens.
- **What must not move:**
  - decision 3's "never" list (no signing, no answers, no typing, no prompting on its own, no settings);
  - decision 4: the window draws; a plugin draws only inside its pane; the approvals area, the "needs you" list, the attention card and
    banner and the sign-in screens never host plugin content; safe mode cannot be rebound;
  - ADR-0102: amber means "needs you" and red means danger, failure or acting without asking; nothing else may wear them;
  - "Needs you, loudly" (`main-window.md`): nothing may hide or out-shout a request.
- **What exists:** the status line (`Console.tsx`, `data-region="status-line"`: machines online, agents, "N need you", the public-reach
  sign), the window's icon set (`Icon.tsx`), the message filter with its rates (`plugins/protocol.ts`), grants with a held version, and
  This device's notification switch (the window never asks for the browser's permission on its own).

### Decision

**C1. Two capabilities, granted like the others, none by default.**

| Capability | What it lets the plugin do | The install screen says (`plugin-cap-*`) |
| --- | --- | --- |
| `status.show` | keep one short segment in the window's status line | "Show a short line at the bottom of the window" |
| `notice.show` | ask the window to show a short notice | "Show you a short notice" |

- Listed under **What it can do** (B1). A version that adds one is held until the person looks again.
- **Not in P3:** a system (OS) notification for a plugin, a sound, the tab title or its count, a badge, buttons or links in either, and
  anything in the terminal client or the phone layout. The desktop app's one notification command (ADR-0048 Amendment A) stays the
  window's own for agents; a plugin notification there would need its own amendment.

**C2. What a plugin may contribute: plain words and one icon of the window's own.**

- **Text:** one line, at most 32 characters for a segment and 120 for a notice. Refused (`bad-text`), as for a prepared prompt (B5):
  control characters, a new line, invisible and direction-changing characters. Drawn as text, never as HTML, markdown or a link.
- **Icon:** optional, a name from a fixed allow-list of the window's icons (`Icon.tsx`; neutral ones such as `check`, `clock`, `gauge`,
  `branch`, `terminal`, `code`, `upload`, `download`, `puzzle`); never `warn`, `bolt` (acts without asking), `bell`, `lock`, `key` or
  any request or danger mark. An unknown name is `bad-icon`.
  No image, colour or style of the plugin's own.
- **Tone:** `neutral` (default), `working` or `done`, drawn from theme tokens. Never the "needs you" amber or the danger red (ADR-0102):
  a plugin cannot look like a request or a failure of the window's.
- **Marked as the plugin's:** the host prefixes every segment and notice with the plugin's **Plugin** marker (theme floor, ADR-0113),
  and its tooltip and accessible name start with the plugin's name ("⟨plugin⟩: ⟨text⟩"). A plugin's words never stand alone as the
  window's.

**C3. Where the host draws them.**

- **The segment:** in the status line, after a separator the window draws, to the right of the window's own items (machines, agents,
  "N need you", the public-reach sign), which keep their place and are never pushed out: the plugin segments are cut first.
  - At most three plugin segments at once, in the order the person sets in the Plugins list; others wait unseen.
  - A click opens or brings forward that plugin's panel (the window's own action, as `pane.open`); it gives the plugin no gesture.
  - The segment lives while one of the plugin's panels is open in the layout (any tab), with its last value; it goes with the last
    panel, with a held, stopped or removed plugin, and in safe mode. No hidden frame keeps it (decision 4, B6).
  - The phone layout and a narrow window show no plugin segment.
- **The notice:** one at a time, in a host-drawn strip just above the status line at the window's start edge (the attention banner
  keeps the end edge), with the plugin's marker and name, its text, **Open** (its panel) and **Dismiss**, all the window's.
  - It is not modal, takes no focus and no key, and goes after 6 s or on Dismiss; an assertive live region is never used (only the
    window's own "An agent needs you" uses one), a polite one says it.
  - **Never over the person's decisions:** while a request card, Review, a dialog of the window, the sign-in screen or the lock is
    open, or a Needs you list has the focus, a notice is not shown and its call answers `busy` (it is not queued: a plugin may try
    again later, within its rate).
  - It never shows while the window is in the background (no OS notification in P3); it answers `unavailable` then.
  - The newest notice replaces an older one of the same plugin; another plugin's notice waits until the strip is free, at most 3 in
    the queue, and one older than 30 s is dropped.

**C4. Rate limits** (on top of B2's 20 messages a second and the action rate):

- A segment's update is taken at most once a second per plugin; faster updates keep only the last value (coalesced, no error).
- A notice: at most one every 30 s per plugin and 10 an hour; over it answers `too-fast`. The same text again within 5 minutes is
  dropped quietly.
- A plugin that keeps sending past its rate is stopped as today (`STOP_AFTER_RATE`).

**C5. Messages.** Version 1 still; new types only.

| From | Type | Fields | |
| --- | --- | --- | --- |
| frame | `status` | `id`, `text`, `icon`, `tone` | `text`: a string or `null` (clears the segment); `icon` and `tone` optional |
| frame | `notice` | `id`, `text`, `icon` | |
| window | `result` | `id`, `ok`, `data` or `error` | as today |

- Codes: `not-granted`, `bad-text`, `bad-icon`, `too-fast`, `busy`, `unavailable`. Over a size bound is `size`, which stops the frame;
  the loader checks first and rejects with `too-long`.
- The loader adds `agora.status(text, { icon, tone })` and `agora.notice(text, { icon })`, each a Promise rejected with the code.
- An older window never loads a plugin that asks for these (an unknown capability refuses the package, B2); the hub's list of
  capability names grows with the window's. No schema message changes.

**C6. Inside the sandbox.**

- Nothing new reaches the frame: the frame keeps its opaque origin, its page policy and no network. The segment and the notice are
  drawn by the window from the message's fields, after its own checks; no plugin markup, style, script or URL enters the window.
- No gesture is needed for either (they change nothing and act on nothing), and neither gives one: a click on a segment or a notice
  is the window's own and does not reach the frame.
- Nothing is stored on the hub or sent to a node; a segment's value lives in this window only.

**C7. Threat model.** A new row, numbered when built:

- **The attacks:** a segment or notice posing as the window's ("1 needs you", "Machine offline", "Update ready: run …"); one that
  draws the eye or the click away from a request card (T44); notice spam; text that hides words (invisible or bidi characters, T46);
  a phishing line that tells the person to run a command or open a site.
- **The answers:** C2 (marker, name, no amber or red, no request or warning icons, plain filtered text, no links or buttons of its own),
  C3 (never over a decision, never takes focus, the window's items keep their place), C4 (rates), safe mode.
- **Residuals:** a plugin can still show a misleading value or sentence under its own name, and a person may act on it outside the
  window; a granted plugin can show a notice that is merely annoying within its rate.

T63 changes with it: "It opens no overlays, dialogs or notifications in rung 1" becomes "it opens no overlays or dialogs; a segment
and notices drawn by the window under C2 to C4".

### Alternatives considered

- **Let the frame draw its own toast or bar (an overlay frame).** Breaks decision 4 (the window draws, nothing over it) and invites
  clickjacking over request cards. Rejected.
- **OS notifications for plugins now.** The browser's permission is the window's, which the person gave for agents; sharing it lets any
  granted plugin speak on the desktop under the window's name. Left for a later amendment, with its own grant and the desktop app's.
- **Free-form colours and icons.** Would let a plugin wear the needs-you amber or the danger red, or a request icon. Rejected for theme
  tokens and an allow-list.
- **Queue notices that came while the person decides.** A plugin could time a burst for the moment a card closes. Rejected: `busy`, and
  the plugin tries again within its rate.

### Build order

1. The capability names and words, the filter's new types and bounds, the loader's two calls, the grant screen.
2. The status-line segment (C3): order in the Plugins list, the three-segment cap, cutting before the window's items, its lifetime.
3. The notice strip (C3): suppression while deciding, the queue, Dismiss and Open, the live region.
4. The hub's capability list, the threat-model row, `plugins.md`, and screenshots in both themes at 1000 px and a narrow window.

### Verification

- **Unit:** the filter (types, bounds, `bad-text`, `bad-icon`, tones); the rates (coalesced segments, `too-fast` notices, repeated
  text dropped); grants held for a version that adds one.
- **Real browser** (`scripts/e2e-plugin-sandbox.mjs`): a segment appears with the marker and goes with the panel; a notice is refused
  (`busy`) while a request card, Review or a dialog is open, and never takes the focus; four plugins show three segments; the window's
  own status items are never cut first.
- **Visual:** the status line with segments and a notice strip, dark and light, at 1000 px; no amber or red in either from a plugin.

### Open questions

- Should a notice be allowed to name an agent the plugin can see (`agents.read`), shown by the window as that agent's name and avatar?
  Proposed: no in P3.
- Should a person be able to mute one plugin's notices without taking away `notice.show`? Proposed: yes, a switch in the Plugins list.

## Amendment D (Accepted 2026-12-13, t-6663): P4, link handlers: a pattern a plugin declares opens its panel with the text the person clicked

Status: Accepted 2026-12-13 (the maintainer: "hepsi önerdiğin gibi, 39 ve 47 hariç", [seventh round, item 43](../backlog/decisions.md#decided-waiting-on-the-build), option (a)).
This is roadmap M5.4 step P4 (t-6663, parent t-6655). Step 3's terminal benchmark is the gate.

### Context

- **What people want from it:** a ticket id (`ENG-4521`), a build id, a trace id, a short commit name in a terminal's output, and a plugin
  that opens the thing for it: its own panel, with the text. Today the person selects, copies and pastes.
- **What must not move:** decision 3's "never" list (no signing, no answers, no typing into a terminal, no prompting on its own, no
  settings); decision 4 (the window draws, a plugin draws only inside its pane; safe mode cannot be rebound); the rule "terminal reading:
  never together with any network capability" (decision 3); Amendment B's turn rule (B3): the frame is inert until the person clicks
  into it, and a click on a terminal link is not a click into the frame.
- **Terminal text is untrusted data** (`docs/security/threat-model.md`), and a pattern a plugin declares is a program the window runs over it.
  The two risks are what the plugin learns about the screen, and what its pattern costs the window.
- **What exists:** the terminal renderer's link layer (`apps/web/src/terminal/renderer.ts`: xterm's web-links addon with the window's own
  `activateLink`, `hoverLink` and `leaveLink`, which say where an http(s) link really goes, F2540); the manifest checks in the window
  (`apps/web/src/plugins/package.ts`), the hub's port of them (`crates/agora-hub/src/plugin_package.rs`) and `agora plugin check`
  (`crates/agora/src/pluginkit.rs`); grants with a held version (`plugins/grants.ts`); `pane.open`'s own action (B1, B4).
- **Hot path.** Terminal rendering and its pointer handling scale with panes x clients (ADR-0022, `docs/design/performance.md`). A
  matcher that runs per frame, per output line or over the scrollback does not fit.

### Decision

**D1. Where matching runs: the window only, for the one line under the pointer.**

- The matcher runs in the terminal renderer's link provider, when the pointer moves onto a line (xterm asks for the links of that line)
  and for no other line. Never on output as it arrives, never over the scrollback or the visible screen in bulk, never in the node, never
  in the hub, never in the event store (terminal bytes stay out of it).
- A line longer than 2,000 characters is not matched. The result of a line is kept while the pointer stays on it; it is dropped when the
  line changes or the pointer leaves.
- Eight patterns at most per plugin and, with several plugins, at most 32 for a window; the cost of one hover is bounded by the number of
  patterns times the line's length times a pattern's length, and a cap in steps (D2) ends a match that runs long.
- The renderer asks nothing of the plugin: no frame is woken, no message is sent, while the person only moves the pointer.

**D2. The pattern language: a safe subset, matched by the window's own matcher, not by `RegExp`.**

A pattern is at most 200 characters and is a sequence of atoms with nothing else:

- a **literal** printable ASCII character, or a backslash and one of `\ . [ ] { } ? # $ ^ * + ( ) |` for that character;
- a **class** `[...]` of printable ASCII characters and ranges (`[A-Z0-9_]`, `[a-f0-9]`, `[./-]`): no negation, no escapes other than the
  backslash form above, no named classes;
- an atom may be followed by `?` or by `{n}` or `{n,m}` with `n <= m <= 128`.

Nothing else: no groups, alternation, backreferences, lookaround, anchors, `*` or `+`, and no flags (matching is case sensitive; a plugin
that wants both cases writes `[Ee]`).

- **A literal prefix of at least 2 characters is required** (`ENG-`, `#`, `ticket/`): a plugin cannot ask to match every line's every word.
- **A match is printable ASCII without a space**, because every literal and class is. It can hold no control character, no bidi override
  and no zero-width character, so what a plugin is handed is plain text by construction. A match is at most 200 characters.
- **The matcher is linear:** one pass over the line with the pattern's atoms as a small state set (no backtracking), at most 20,000
  steps for a line; at the cap the line has no links. It is written once, in TypeScript, for the window, with the same rules ported to
  Rust for the hub and `agora plugin check`, and both are tested against one file of vectors (`apps/web/src/plugins/linkVectors.json`,
  read by a Rust test too; the same way the other shared vectors are used), including adversarial patterns (`a{1,128}a{1,128}a{1,128}`
  over a long line of `a`).
- **The longest match at the leftmost start wins** in a line; matches of one plugin never overlap.

**D3. The grant: a capability `links.handle`, granted like the others, none by default.**

| Capability | What it lets the plugin do | The install screen says (`plugin-cap-*`) |
| --- | --- | --- |
| `links.handle` | have text it names in a terminal offered as a link that opens its panel | "Turn text in a terminal that matches its patterns into links to its panel" |

- **Declared** in the manifest's `capabilities` together with `links` (D6); one without the other refuses the package. The install
  screen lists each pattern under it, as text: the plugin's `label` and its pattern, so the person sees what it will look for.
- **A version that asks for it, or that changes a pattern,** is held until the person looks again (the existing rule: a plugin that
  changes what it matches changes what it can learn).
- **It counts as terminal reading** for decision 3's rule: a plugin with a network capability (none exists today) cannot hold it.
- **Safe mode turns it off,** like every grant; a held, stopped or removed plugin has no links.
- **Removable** in the Plugins list like the others; removing it removes its links at the next hover.

**D4. What the plugin receives: the matched text, once, after a click, as data.**

- On the person's click on a link (the window's own pointer event on its own link layer, `isTrusted`), the window opens the plugin's
  panel (D6, `panel`), then sends the frame one new message `link` with `{ text, pattern_id }`: the matched text (D2, at most 200
  ASCII characters) and the id of the pattern that made it. Nothing else: not the line, not the lines around it, not the pane, not the
  agent, not the position.
- **Never without a click,** not on hover, not on a timer; the plugin learns of a terminal's text only what the person chose to click.
- **It is not a gesture for the plugin.** The frame stays inert; `open`, `focus` and `prepare` still need B3's turn, which a link click
  does not start. The plugin cannot do anything with the text but show it in its own pane.
- If the panel's frame is not ready, the window keeps the one message until the frame has sent `boot` (the loader is ready) and drops it
  after 5 seconds; a second click replaces a waiting one (a plugin never has a queue of them).
- The message is rate limited with the others (`plugins/protocol.ts`); an older frame that does not know `link` ignores it.

**D5. How it shows, and which link wins.**

- **A link:** an underline while the pointer is on it, drawn by the window in a style that says "plugin" (a dotted underline), and a
  tooltip by the window's own words naming the plugin and the pattern's label: "Open in {plugin}: {label}". The plugin's name and label are
  shown as text; neither can look like the window's own words (the existing rule for plugin words).
- **The window's own http(s) links win** over a plugin's where the two overlap (the address the person sees is the one that opens,
  F2540); a plugin never replaces what an http link does.
- **Two plugins matching the same text: the first granted wins** (the order in the Plugins list, which the person sets, as for status-line
  segments in Amendment C). No menu in the first version (Open question 1).
- **Nothing is underlined without the pointer:** the screen does not change while no one hovers.
- **The phone's terminal and the conversation view have no plugin links** (D7).

**D6. What a click may do, and the manifest's `links`.**

- A click opens that plugin's own panel, as `pane.open` does (B1, B4: beside the pane, or brought forward where it is open already), and
  posts D4's message. **Nothing else.** The refusals of B4 apply in the window's own words and give the plugin no answer: while an
  approvals area, a dialog or a Review has the window, or the layout is full (`no-room`), the click does nothing but say so.
- **The manifest field `links`:** an array of at most 8 objects `{ id, pattern, panel, label }`:
  - `id`: `[a-z0-9-]`, 1 to 32, unique in the plugin (the `pattern_id` of D4);
  - `pattern`: D2, at most 200 characters;
  - `panel`: one of the plugin's own panel ids (as `open`'s `panel`);
  - `label`: text, 1 to 40 characters, no control or bidi character (the tooltip).
- **Checked three times, by one rule:** the window's loader (`package.ts`), the hub's port (`plugin_package.rs`) and `agora plugin check`.
  A package with an unknown pattern construct, too long a pattern, a prefix under 2 characters, a missing `capabilities` entry, or a
  `panel` the plugin does not have is refused with a stable code and the pattern's id; never run partly.
- **An older window never loads a plugin that asks for it** (an unknown capability or manifest field refuses the package, B2); the hub's
  list of capability names and manifest fields grows with the window's, with the vectors file shared.

**D7. What stays out.**

- Links in the conversation view (Markdown from an agent is another untrusted surface with its own link rules, F2540) and on the phone's
  terminal (no hover; touch is another design).
- Node-side handlers and anything that reads output as it arrives: that is the node-side automations ADR (after P5).
- A plugin opening a URL, an agent, a file or another plugin's panel for itself.
- Handing the plugin the rendered screen, the scrollback or the line around a match.
- Matching in the terminal of a pane that is not hovered, or while the window is not visible.

### Verification

A red test for each rule, seen failing before the code is written (the pattern and package checks first):

- **Pattern language:** vectors for every accepted and refused construct (each refused one by its code), the prefix rule, the 200 and 128
  limits, the printable ASCII rule (a match never holds a space, control, bidi or zero-width character), longest-leftmost, and the
  adversarial vectors under the step cap; the same file read by the window's tests and by a Rust test of the hub's port; a mutation that
  lets `*` or a group through turns a test red.
- **Matching scope:** the provider is called for one line; no matching happens on output, on a hover over an empty cell, for a line over
  2,000 characters, or while a pane is not the hovered one; a long scrollback is never walked (a counter on lines examined).
- **Grant:** `links.handle` not granted: no link, no hover work; a held version after a changed pattern; safe mode: no links; a plugin
  with an invalid `links` is refused whole.
- **Click:** the message carries only `text` and `pattern_id`; none on hover or timer; none for a `click` that is not `isTrusted`; the
  frame stays inert and an `open` right after still answers `no-gesture`; the panel opens as `pane.open` does and refuses as B4 does;
  waiting for `boot` and the 5 second drop.
- **Priority:** an http link and a plugin link on the same text: the http one opens; two plugins: the first granted.
- **Hover cost, a benchmark:** a 10,000-line scrollback with 8 patterns on one plugin and 32 across four, pointer moved across lines at
  60 Hz; the number goes in the build's commit message; the gate is no measurable change in `scripts/perf-panes.mjs 16` with the
  capability granted and a bounded cost per hovered line, set by that measurement before the code is accepted (ADR-0022: a hot-path
  change needs one).
- **Browsers:** `scripts/e2e-plugin-actions.mjs` (a new link scenario) in Chromium and in WebKit, the desktop app's webviews on macOS, Windows
  and Linux (step 4), both themes for the tooltip and underline (screenshots read), and the Docker visual regression if a baseline moves.
- **Docs:** `docs/ux/plugins.md` "Link handlers", the install screen's words in en and tr (`plugin-cap-links-handle`), a threat-model row
  (matching cost; a plugin learning the screen; spoofed link text; a click that reaches a decision card), and the manifest spec.

### Build order

1. Record this amendment and the maintainer's decision (2026-12-13).
2. **The manifest's `links` and its checks** (t-6655 step 2): the matcher and vectors, `package.ts`, the hub's port and `agora plugin check`,
   the capability name in the hub's list, no terminal change yet. Risky: the hub's plugin checks; agent-224 reviews.
3. **Terminal panes offer a plugin's links** (step 3): the link provider, the grant and its install words, `link`, the hover and
   tooltip, the benchmark. Risky: the sandbox and terminal text into a plugin; agent-224 reviews.
4. **Proofs in the three desktop webviews** (step 4), then roadmap M5.4 P4 ticked, `plugins.md`, this ADR's build line.

No `schema/` change: the plugin messages are `postMessage` types and the hub's list is code (as Amendments B and C).

### Alternatives considered

- **A full regular expression (`RegExp`):** rejected. Backtracking engines can be made to run for minutes by a short pattern over one
  line (a plugin would hang the window), the engines differ (the hub's Rust port could not check what a webview runs), and unbounded
  patterns match a whole line, which is the screen.
- **Matching in the node, or on output as it arrives:** rejected. It puts a plugin's program on the hot path for every byte of every pane
  (ADR-0022) and moves terminal text toward the event store, which it never enters.
- **Highlighting every match on the screen at all times:** rejected. It reads the whole visible screen for a plugin and changes the
  display with no pointer; a hover reads one line the person is already looking at.
- **A plugin's own JavaScript matcher in its frame:** rejected. The frame would need the terminal's text, which is exactly "terminal
  reading"; the pattern keeps the plugin blind to everything the person did not click.
- **Only a URL scheme (`agora-plugin://...`) that tools print:** rejected as the only way. It needs the tool's cooperation; ticket ids
  and build names are printed as they are.
- **A menu when two plugins match:** defer it until people ask. The first granted plugin wins.

### Choices for the first version

1. **Two plugins matching the same text:** the first granted wins. Revisit a menu if people ask.
2. **Pattern alphabet:** printable ASCII in the first version. Supporting other scripts needs its own review of hidden and look-alike characters.
3. **Grant count:** the 32-pattern window total (D1) is the cap.
4. **Conversation links** wait for a later amendment. The terminal client has no plugins.

## Amendment E, hub link grants (Accepted 2026-12-15)

Status: Accepted 2026-12-15 by the maintainer, in the conversation with the leader (t-6676). Named Amendment E here because Amendment D (link handlers) is already Accepted above.

D3 requires a person to review a changed link declaration. A local development grant
can keep the declarations the person saw. A hub grant is shared across windows.
`PluginGrantSet` already verifies the package SHA-256 the person reviewed, and
`PluginInfo` identifies the package a window fetched. `PluginGrantList` currently
returns only the grant's version and capabilities. The version can stay the same
when a package is replaced, and separate package and grant reads can observe
different installations.

- Add an optional package SHA-256 field to `PluginGrant` for the link declarations
  the person reviewed. The hub records the SHA-256 checked by `PluginGrantSet` for
  packages declaring `links.handle`, including a review that leaves the capability
  off.
- In the same transaction that replaces a package, carry the link grant's binding
  forward only when its reviewed declarations equal the new package's declarations.
  A changed or removed declaration clears the binding. The other capabilities keep
  their existing grant behavior.
- A window offers a hub package's links only when the package it checked has the
  grant's bound SHA-256 and the person granted `links.handle`. An older grant or hub
  that supplies no binding leaves this capability held for review. The pending
  click uses the same checked package identity as the frame receiving it.
- Verify unchanged declarations across updates, changed declarations at the same
  version, denied and legacy grants, and package and grant reads on either side of
  a concurrent update.

This changes the protocol only by appending an optional field. The remaining
decisions in Amendment D are unaffected. Implementation starts after the maintainer
accepts the amendment and explicitly approves the schema change.

## Amendment D, status of the build (2026-12-15, t-6676) and Amendment E

Step 3 is built for granted local development plugins and hub packages whose link
grants match the checked package digest (t-8481). The provider matches only
the hovered terminal row. A click opens the declared panel and delivers the
matched text and pattern ID.
The three desktop webview proofs are tracked in step 4 (t-6678).

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- Amendment B, B7: the threat-model row landed as T82 (`docs/security/threat-model.md`), not as one of T65 to T69, which other rows took.
- Amendment C: "built after the current M8 work" is done (`95e3d5d3d`).

## Amendment F (Proposed, 2026-12-26, t-6685): P5, read-only event hints in the window

Status: Proposed. Nothing is built before maintainer acceptance. E already names hub link grants; F is P5.

### Purpose and boundary

Existing `read`/`watch`/`update` already deliver snapshots and keep their meaning. P5 adds coalesced
change hints, not history. It uses window state only: no hub/node requests or execution dependency.

### Proposed decision

**F1. Three topics, with no free text.**

| Topic | What causes a hint | Required existing grant |
| --- | --- | --- |
| `agents` | An agent is added, removed, or changes state in the pane's project | `agents.read` |
| `theme` | The window's drawn theme changes | `theme.read` |
| `panel` | This frame's own pane becomes visible or changes its binding | `pane.context` |

Hints carry no agent records. A plugin reads its already granted view for data. A tool pane follows
its agent's project; a global pane follows the selected project. The host chooses scope, never a
plugin-supplied project. With no allowed project, agent hints are unavailable. Other projects cause
no observable hint, count, or sequence gap. Existing reads keep their contract; P5 adds no authority.

**F2. Never through P5.** No terminal text, scrollback, conversation or mesh message bodies, prompts,
task titles, file paths or contents, approval details, secrets, or names/IDs of other projects. No
raw store event, window state object, built-in panel context, DOM event, input, or another plugin's
activity crosses this interface, even with other read grants. No hint invokes an action or counts
as a gesture. Existing sandbox, network/signing restrictions and gesture checks remain binding.

**F3. Subscribe explicitly, reuse the grants.** Add separate `subscribe` and `unsubscribe` bridge
messages and a host `event` reply; existing message shapes stay. Subscribe names a checked request
ID and at most three topics. An event holds only that ID, dirty topic names and boolean `resync`.
Existing exact-shape/size/rate checks apply. Refuse the whole request if any topic lacks its grant;
no duplicate `events.read` grant. A subscription consumes an existing per-frame watch slot (limit 16).
The SDK exposes it only with a supporting loader; older hosts use watches, with no new messages.

**F4. Lifecycle and losses.** Subscribe and resume start with `resync: true`. Delivery requires a
visible pane/window. Hidden: suspend listeners, keep bounded configuration only, no queue or missed
count. Return: one resync hint. Ordering/intermediate states are lost; this cannot count completions.
A binding/project change discards pending hints before resync. Grant removal, unload, disconnect,
plugin removal or safe mode cancels it. Recheck scope/grants before posting, including after async
work; an old binding's delayed hint never reaches its replacement.

**F5. Bound the host's cost.** Proposed limits, not measurements: one subscription per frame,
eight active event subscriptions across a window, one shared flush at most every 200 ms, and one
event of at most 512 UTF-8 bytes per subscription per flush (at most 20 KiB/s for all eight).
Pending storage is three dirty bits and resync, no per-agent queue. Excess subscriptions answer
`too-many`; changes coalesce. No visible subscribers: no P5 listeners/timers/projection/serialization.
Input/rendering take priority. Proposed host flush budget: 2 ms p95 on the declared rig; defer dirty
bits when a slice runs out. Arbitrary plugin JavaScript is not bounded: WebKit's freeze risk remains.

### Verification and what stays out

After acceptance: fake-clock tests for grants, isolation, revocation/stale bindings, hide/resume,
caps/storage, old hosts, safe mode and gestures. Benchmark zero/eight subscribers, 500 agents/50
projects, terminal output/input: publish rig, before/after CPU, allocations, flush p95 and input
latency against ADR-0022. Prove delivery/cancellation in Chromium/WebKit and three desktop webviews;
update SDK/sample/manual/threat model/changelog. No hub wire change is proposed; any discovered
schema need requires its own ADR and explicit approval first.

Excluded: usage/task/chat/file event feeds, replay, reliable delivery, background subscriptions,
cross-project subscriptions, notifications, flow timers and node automations (t-6686).
Recommendation: keep the watches until a real plugin needs more; nobody has asked yet. Alternative:
the three bounded hints above, only after maintainer acceptance. Bring this with the next open questions.
