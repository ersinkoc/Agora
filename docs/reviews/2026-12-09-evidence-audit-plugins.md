# Evidence audit: plugins in the web window (t-5146)

Date: 2026-12-09. Baseline: `615a2ae9a`. Roadmap: M1.5, review debt. Machine: blackview, Linux. Engines: Chromium 156.0.8078.4 and
WebKit 27.2 (Playwright's builds, the engines of the browser and of the desktop app's webview on macOS and Linux). Finding IDs
F2490–F2499 were reserved; none was needed.

**Result: no finding.** Every path in the table below held as
[ADR-0114](../adr/0114-community-plugins-run-sandboxed-and-ask-for-what-they-see.md) and its Amendments A to C say for the frame, the
bridge, the grants, actions, status and notices and the frame page's headers, and as the threat model's plugin rows T63, T82 and
T115 say, with T68 for the catalog's install path. The catalog was read only
where it names an archive's address (3b). One documented residual is restated below: a plugin the owner removes or replaces keeps
running in an open window until it loads again.

## Scope

- **The window:**
  - the plugin frame and its bridge (`apps/web/src/plugins/PluginFrame.tsx`, `protocol.ts`);
  - what a plugin is shown (`projection.ts`) and the grants (`grants.ts`, `registry.tsx`);
  - packages (`package.ts`) and safe mode (`safe.ts`);
  - the frame's loader (`apps/web/public/plugin-frame.js`).
- **The hub:**
  - the page policies and asset serving (`crates/agora-hub/src/web.rs`);
  - the installed plugins and grants (`plugins.rs`), the package check (`plugin_package.rs`);
  - the catalog and its archive addresses (`plugin_catalog.rs`, `theme_catalog.rs` `file_url`).

## Method

- **Real engines, the hub's real headers.** The proofs run the built window in headless Chromium and WebKit. They use a local server
  that sends each path the headers the hub sends, read from `web.rs` by `scripts/hub-headers.mjs` (the same harness as
  `scripts/e2e-plugin-sandbox.mjs`).
- **A disposable hub.** The header check (ALIAS) and the existing `scripts/e2e-plugin-hub.mjs` start a throw-away hub and node from a
  debug build in their own temporary `AGORA_HOME` (`scripts/browser-harness.mjs`). The build was made earlier the same day from the
  tree pushed as `615a2ae9a`.
- **Test plugins only.** Plugins written for the proof are loaded as development plugins with a seeded grant; the hub script uses its
  sample plugin and a test catalog key. No person's hub, node, agent or account was used.
- **Controls first.** Every case has a control that must hold before it counts: the plugin ran, the window answers its own granted
  read, and the forger reached the other frame. A refusal is judged from outside the frame (Playwright reads the frame's state) or from
  the server's request log, never from the plugin's word alone.
- **The proofs**, kept in the ignored `.temp_files/t5146/` on blackview:
  - P1 to P3, `probe_t5146_plugins.mjs`: run twice in each engine, unchanged. In all four runs 8 controls and 8 cases held,
    `PROBLEM NOT REPRODUCED`, exit 0.
  - ALIAS, `probe_t5146_alias.mjs`: sends raw request lines (so no client tidies the path) for the frame page's path and ten other
    spellings to a disposable hub. Its control holds (the exact path is the frame page), then `PROBLEM NOT REPRODUCED`, exit 0.
- **The baseline:** the existing plugin e2e scripts and unit tests were run on the same tree (Validation).

## Results

| # | Question | Path probed | Result | Evidence |
|---|---|---|---|---|
| 1a | Can a plugin call a bridge method it did not declare? | read, watch or action of a capability not granted | Refused: `not-granted`; unknown names `unknown-capability` | P3; `protocol.test.ts`, `panel.test.tsx`, e2e actions |
| 1b | | another plugin's frame posts the window's own messages into the victim's frame through `parent.frames`: a `load` with its own script (before and after the victim loaded), `result` and `update` for the victim's watch ids, a `command` | Refused: the victim took nothing (its watch held only the window's answer, no command, no forged load). The loader takes a message only from its parent (`plugin-frame.js`, `e.source !== host`). | P1, both engines |
| 1c | | a forged source: a page, another frame or an extension posts to the window | Refused: the window takes a message only from a frame it made (`messageRouter`, by `event.source`), and counts the rest | `protocol.test.ts` |
| 1d | | a nested frame | Refused: `frame-src 'none'` in the frame; a frame the plugin makes has an opaque origin of its own, so it hands back no fresh WebRTC constructor | e2e sandbox (WebRTC section) |
| 1e | | the frame navigates itself to an outside address or to a blob page it made | Refused by the window's `frame-src 'self'` | e2e sandbox |
| 1f | | the frame navigates itself to the hub's own pages: `/plugin-frame.html`, `/`, `/index.html`, `/api/session`, a missing asset | Each page but the frame page refuses to be framed (Chromium shows its error page, WebKit an empty opaque document). The frame page runs a fresh loader, which the window does not load again, because a frame is booted once. No plugin code, app shell or API body was in the frame afterwards. | P2, both engines |
| 1g | Can a plugin act on an agent, project or terminal outside its grant? | `open`, `focus`, `prepare` naming an agent its view does not hold, a panel not its own, without the person's turn, during a dialog | Refused: `unavailable`, `no-gesture`, `busy`, `bad-text` as B2 to B5 say | `panel.test.tsx` (lines 308–404); e2e actions (Chromium and WebKit, 21 each) |
| 1h | | an action sent from a timer, with no input from the person | Refused: the window reads its own activation (`PluginFrame.tsx`, B3), and a message has no field to claim one. Timer messages before any input and after the activation runs out find none; a click or key inside the opaque frame gives the window its activation only while the frame is in use and focused | e2e gesture (Chromium and WebKit, 15 each) |
| 1i | Can a plugin pose as the window or flood it through status and notices (T115)? | status lines, notices, the grant for each, a decision on screen, a narrow window | Held: each needs its own grant; the window draws them as one plain line with the plugin's name, yields to a decision and keeps its rates | `presentation.test.ts`; e2e presentation (Chromium and WebKit) |
| 2a | Can a plugin read window state beyond its permission? | the window's document, `localStorage` and address; `document.cookie`, its own `localStorage` and IndexedDB | All threw `SecurityError` | P3, both engines |
| 2b | | the answers it is given | Only the plugin view (`projection.ts`): no requests or answers, terminal, preview, prompt, key or settings; the chat without permission entries | `projection.test.ts` |
| 2c | | requests to the hub carrying the person's credentials, which `script-src 'self'` would allow | Not applicable: the hub sets no cookie outside its preview ports (separate origins), and JSON sent with `nosniff` does not run as a script | `web.rs` (no `Set-Cookie`) |
| 3a | Does a plugin's asset path escape its own folder on the hub? | traversal, encoded slashes, symlinks | Not applicable by construction: a hub plugin is a SQLite row fetched by id and SHA-256 (`PluginFetch`), never a file the hub serves. The window's own files: `safe_relative` plus `canonicalize` under the root refuse `..`, `\`, `%2e%2e` and `:`. | `web.rs` tests; e2e plugin-hub (the package fetched from the hub and drawn) |
| 3b | | the catalog archive's address | Only `[A-Za-z0-9._/-]`, no empty, `.` or `..` part, under the index's folder on the same host | `theme_catalog.rs` `file_url_ending` |
| 3c | Are the frame page's type and policy what the ADR says? | the served headers, and ten other spellings of the frame page's path | Only the exact path `/plugin-frame.html`, with or without a query or fragment, is answered as the frame page: `SAMEORIGIN` and the frame policy of Amendment A (`web.rs`: `path == PLUGIN_FRAME_PATH`). Spellings that reach the same file (`//`, `/./`, `/.//`, a trailing `/`) are answered as a window page, `DENY` with the window's policy, so they cannot be framed. Others answer 404 (`/x/../`, other case, `%70`) or the window's shell (`%2e`), all `DENY`. A test holds the window's copy of the frame policy equal to the hub's. | ALIAS; `panel.test.tsx`, e2e sandbox |
| 3d | | the window's and the hub's package checks disagreeing | The window's `JSON.parse` keeps the last of two duplicate keys, while the hub's reader refuses duplicates. That matters only for a local development file, which runs in one browser; a hub package passed the hub's stricter reader first. | code |
| 4a | Are a removed or downgraded plugin's grants taken back in an open window? | the person changes the grant ("What it can see", "Stop showing") | At once: the frame is keyed by its grant, package revision and bound agent (`registry.tsx`), so it starts again with the new grant and its old watches close | code (`registry.tsx`, the `PluginFrame` key); "Stop showing" in `hubDialog.test.tsx` |
| 4b | | the owner removes the plugin on the hub | Documented residual: the hub forgets its grants at once, and an open window keeps it running with the grant it started with until it loads again (`docs/ux/plugins.md`, "Removed on the hub, gone at the next load") | `plugins.rs` test `a_package_is_installed_listed_replaced_and_removed_with_its_grants`; `hub.test.ts`; e2e plugin-hub ("the owner removes it", "at the next load it is gone") |
| 4c | | the owner replaces it with another version, newer or older | The hub keeps the person's grant for the version it was given for. At the next load the window answers the new version only for what it asks and the person allowed; one that asks for anything new is held until the person looks again, and one that asks for less keeps only that. An open window keeps the version it started until it loads again, as in 4b. | the same `plugins.rs` test; `hub.test.ts` ("holds a version that asks for more until the person looks again"); `grants.ts` `granted` |

## Observations, not findings

- **`location.ancestorOrigins` names the hub's origin to a plugin**, in both engines, and `parent.frames.length` gives the number of
  frames in the window. A plugin can connect nowhere, so it can only show these inside its own pane. No contract keeps the hub's
  address from a plugin.
- **A removed or replaced plugin keeps running in an already open window** (4b, 4c). This is the documented behaviour, not a gap against the contract.
  Ending it at once would need the hub to tell windows when the plugin list changes. That is a protocol message (an ADR), and it is
  left as it is.

## Boundaries

- P1 to P3 use development plugins with seeded grants. The hub's install, grant, removal and catalog paths were driven only by the
  existing `scripts/e2e-plugin-hub.mjs` (Chromium); a replaced or older version (4c) rests on the unit tests.
- No new regression test was added, since there was no finding. P1 (another frame speaking for the window) and P2 (a frame navigating to
  the hub's own pages) are not in the repository's e2e scripts; they could join `scripts/e2e-plugin-sandbox.mjs`.
- The desktop app's webviews (WKWebView, WebView2, WebKitGTK) were not run. Playwright's WebKit stands in for the macOS and Linux
  engine.
- The plugin-hub script was run in Chromium only.

## Validation

- The proof, unchanged between runs: Chromium 2 of 2 and WebKit 2 of 2, each 8 controls and 8 cases held, exit 0. Two invalid tries
  are not counted: the harness first seeded scripts instead of packed plugins, and WebKit first started without its library wrapper.
- ALIAS against a disposable hub: control held, `PROBLEM NOT REPRODUCED`, exit 0.
- The existing e2e scripts, all exit 0:
  - `e2e-plugin-sandbox.mjs`: 48 of 48 in Chromium and in WebKit.
  - `e2e-plugin-actions.mjs`: 21 ok in Chromium and in WebKit.
  - `e2e-plugin-gesture.mjs`: 15 ok in Chromium and in WebKit.
  - `e2e-plugin-presentation.mjs`: PASS in Chromium and in WebKit. Its WebKit flag is `--webkit`; a first run with `--engine webkit`
    ran Chromium and is not counted.
  - `e2e-plugin-hub.mjs` with a disposable hub and node: 12 of 12 in Chromium.
- `npx vitest run src/plugins`: 17 files, 172 tests passed. The web build (`npm run gen && npm run build`) passed.
- The hub's tests for these files (`web.rs`, `plugins.rs`, `plugin_package.rs`, `plugin_catalog.rs`) are in the agora-hub lib suite,
  which passed earlier the same day (1350 passed on `5aad8f919` with t-4725). It was not run again, since this round changes no code.
