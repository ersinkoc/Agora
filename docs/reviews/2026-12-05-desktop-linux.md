# The desktop app on Linux: links, the plugin frame and the preview, 2026-12-05 (t-2272)

The Linux part of the follow-up "Run the desktop app's links on each system" (t-832 desktop audit), run with the
[checklist](2026-12-04-desktop-links-checklist.md). An agent session (Claude Code, agent-22) on gmktec-ubuntu (Ubuntu 26.04.1,
GNOME Shell 50.1 on Wayland, WebKitGTK 2.52.6) drove the app on the person's unlocked desktop.

How it was run:

- **The build.** A debug build of the desktop app at `995700d7c`, with a test identifier (`dev.agora.desktop.t2272`, through
  `TAURI_CONFIG`), so its saved hub and webview data stayed apart from any installed Agora. It ran on Wayland, as a person starts it.
  Its saved hub, window place and webview data were deleted afterwards.
- **The scratch setup.** `target/debug/agora` and the page (`apps/web/dist`) from `995700d7c`, in a scratch home: a hub on
  `127.0.0.1`, one Shell agent (a plain `bash --norc` prompt) and one fake structured agent (`agora-fake-agent --acp`). No real agent,
  account or token, and never the machine's own Agora. The dark-theme screenshots were taken after `a19d5afab` (t-2276) landed: the page
  was rebuilt from it and served by the same hub, the app unchanged.
- **The opener.** A stand-in `xdg-open` first in the app's `PATH` logged each address it was given; nothing reached a browser.
- **Clicks.** No real clicks: Wayland gives a session no way to send them without a tool this machine lacks. Each click was the page's
  own (`element.click()`, and `mousemove`/`mousedown`/`mouseup` with Ctrl for the terminal), sent through WebKitGTK's remote inspector
  (`WEBKIT_INSPECTOR_HTTP_SERVER`) with `emulateUserGesture`. Without a user gesture WebKitGTK blocks the new window before the shell is
  asked (`javascript-can-open-windows-automatically` is off), so a plain scripted click opens nothing on Linux. A real click carries
  the gesture; it is still for a person to try (below).
- **Screenshots.** WebKit's own snapshots of the page (`Page.snapshotRect`), in both themes.

**Result:** links, navigation, new windows and the preview behave as the rules say. **The plugin frame stays empty** (finding 1): its
page's own `<meta>` policy refuses the frame's loader in WebKitGTK. The page blanked once at one width, the bug t-2276 fixed meanwhile;
with that fix it did not (finding 2).

| # | What happened | Result |
|---|---|---|
| L1 | The fake agent echoed `https://example.org/t2272-chat` as a link ([01](../screenshots/desktop-linux-2026-12/01-chat-link-light.png), [02](../screenshots/desktop-linux-2026-12/02-chat-link-empty-plugin-frame-dark.png)). A click: one `open https://example.org/t2272-chat` in the opener's log, and the window stayed on the hub's page. | ok |
| L2 | The same link again: a second `open`, the window stayed. | ok |
| L3 | `echo https://example.org/t2272-term` in the Shell agent's terminal, then a Ctrl+click on it ([03](../screenshots/desktop-linux-2026-12/03-terminal-link-light.png), [04](../screenshots/desktop-linux-2026-12/04-terminal-link-dark.png)): one `open`, the window stayed. A click without Ctrl opened nothing. | ok |
| L4 | The same terminal link again: a second `open`, the window stayed. | ok |
| L5 | Settings → Agents, the codex-acp card's repository link: `open https://github.com/agentclientprotocol/codex-acp`. | ok |
| L6 | `location` set to `https://example.org/`, `file:///etc/hosts`, `http://localhost:<tunnel port>/`, and the hub's own `https://127.0.0.1:17544/` and `https://localhost:17544/`, each without and the first two also with a user gesture. The window stayed on the hub's page every time; the opener's log stayed empty. | ok |
| L7 | `window.open` with `javascript:alert(1)`, a `javascript:` address that would mark its opener, `file:///etc/hosts`, `data:text/html,hi` and `about:blank`, each with a user gesture. Each returned `null`; no dialog and no second webview appeared (the inspector listed one page), the opener was not marked, nothing reached the opener, and the window stayed. | ok |
| P1 | The sample plugin, packed with `scripts/pack-plugin.mjs`, loaded for development with its grants (the three keys the macOS run seeded). The frame loaded `/plugin-frame.html` with `sandbox=allow-scripts`, but stayed empty ([05](../screenshots/desktop-linux-2026-12/05-plugin-frame-empty-light.png), [02](../screenshots/desktop-linux-2026-12/02-chat-link-empty-plugin-frame-dark.png)): finding 1. | **no** |
| P2 | A reload with the plugin's pane open: the window stayed on the hub's page and the frame loaded `/plugin-frame.html` again, empty as in P1. With the page's `<meta>` policy taken out of a copy of `apps/web/dist` served by the same hub, the frame listed both agents, also after a reload ([06](../screenshots/desktop-linux-2026-12/06-plugin-frame-header-only-light.png), [07](../screenshots/desktop-linux-2026-12/07-plugin-frame-header-only-dark.png)). | ok (the frame: finding 1) |
| V1 | A scratch `python3 -m http.server 18395 --bind 127.0.0.1`, opened from the Preview pane, in each theme. The pane says this window cannot reach the preview's own port, with no "Opening the preview…" under it ([08](../screenshots/desktop-linux-2026-12/08-preview-refused-light.png), [09](../screenshots/desktop-linux-2026-12/09-preview-refused-dark.png)). Nothing reached the opener and the window stayed. | ok |
| V2 | **Open in a new tab**, twice, with a user gesture: nothing reached the opener, no second webview, the window stayed. | ok |
| V3 | **Close**: the pane went back to "No previews are open, and no apps have been reported." It stayed so after the scratch server was stopped. | ok |

## Findings

1. **The plugin frame stays empty in WebKitGTK.** The frame's console says
   `Refused to load http://127.0.0.1:<port>/plugin-frame.js because it does not appear in the script-src directive`.
   - The page carries two policies. The hub's header names the page's own origin beside `'self'` (`plugin_frame_csp` in
     `crates/agora-hub/src/web.rs`), and allows the loader. The copy in the page itself (`apps/web/public/plugin-frame.html`, a
     `<meta>` kept for the development server) has only `script-src 'self' blob:`. A browser applies both.
   - The frame is opaque (`sandbox allow-scripts`), so in WebKitGTK 2.52.6 `'self'` in the `<meta>` policy matches nothing, and the
     loader is refused. A WebKit2GTK 4.1 page with nothing of Agora's in it shows the same: a sandboxed frame loads its own script
     with the header policy alone, and not with the `<meta>` one, nor with both.
   - With the `<meta>` taken out of a copy of the served page, the frame drew the agent list in the app (P2). The macOS run (WKWebView)
     drew the frame, so this WebKit treats the `<meta>` differently from that one; any WebKitGTK browser (GNOME Web) is likely hit the
     same way. It is the plugin sandbox's policy, not Linux-only code, so it went to agent-191 rather than a fix in this run.
   - Fixed by t-2295 ([below](#finding-1-fixed-p1-and-p2-again-2026-12-05-t-2295)).
2. **The page blanked at 1252 px wide** with the plugin's pane split beside a tab group holding Preview and an agent pane: React error
   #185, as Windows finding 3 found. That is t-2276; its fix (`a19d5afab`) landed during this run. With the page rebuilt from it, the
   same saved layout at the same width loaded and drew.

Notes, no change asked:

1. Each load logs that `notification.is_permission_granted` is not allowed and that `ipc:` is refused by `connect-src`. The page is
   granted none of the notification plugin's commands on purpose; the shell's own notices do not use them.
2. The first app process of the run ended without a message, log or core dump around a restart of the scratch hub; it had been started
   with `nohup` from the session's shell. Started on its own (`setsid`), the app stayed up through two more hub restarts and
   reconnected each time, so it is not counted as a finding.

## Finding 1 fixed: P1 and P2 again (2026-12-05, t-2295)

The hub now writes the frame page's own `<meta>` policy from the header's source: the header's policy without `sandbox` and
`frame-ancestors`, so it names the page's origin beside `'self'` too (`plugin_frame_page` in `crates/agora-hub/src/web.rs`). The same
app build (a new test identifier, `dev.agora.desktop.t2295`) on a scratch hub built with the fix, serving `apps/web/dist` as it is:

| # | What happened | Result |
|---|---|---|
| P1 | The served page's `<meta>` named `https://127.0.0.1:<tunnel port> http://127.0.0.1:<tunnel port>` beside `'self'`. The frame (`/plugin-frame.html`, `sandbox=allow-scripts`) loaded its loader and listed both agents from the hub ([10](../screenshots/desktop-linux-2026-12/10-plugin-frame-fixed-light.png)). | ok |
| P2 | A reload with the plugin's pane open, in the dark theme: the frame loaded again and listed both agents, the window stayed on the hub's page, and nothing reached the opener ([11](../screenshots/desktop-linux-2026-12/11-plugin-frame-fixed-dark.png)). | ok |

## Links, the plugin frame and opening Agora in the browser (2026-12-06, t-2886)

t-2886's Linux half: the [links checklist](2026-12-04-desktop-links-checklist.md) again, in the app built at main (`e163cf57b`, 0.3.56
sources, with ADR-0048 Amendment B's **Open Agora in the browser** and the page's fix `1de54f3c7`), plus the plugin frame's own links
(P3) and the browser button (B1, B2) as the [macOS](2026-12-03-desktop-macos.md#links-the-plugin-frame-and-opening-agora-in-the-browser-2026-12-05-twelfth-run)
and [Windows](2026-12-04-desktop-windows.md#links-the-plugin-frame-and-opening-agora-in-the-browser-2026-12-06-third-run) runs did. An
agent session (Claude Code, agent-199) on blackview (Ubuntu 26.04.1, GNOME Shell 50.1 on Wayland, WebKitGTK 2.52.6).

How it was run:

- **The build.** A debug build of the desktop app from a clean export of `e163cf57b`, with a test identifier
  (`dev.agora.desktop.t2886`, through `TAURI_CONFIG`), on the person's Wayland session. Its saved hub (`hub.json`, written by hand
  with the scratch hub's address and CA, so the app connected at start), window place and webview data were deleted afterwards.
- **The scratch setup.** `agora`, `agora-fake-agent` and the page (`apps/web/dist`) from the same export, in a scratch home: a hub on
  `127.0.0.1`, one Shell agent (`bash --norc`) and one fake structured agent (`agora-fake-agent --acp`). No real agent, account or
  token, and never the machine's own Agora. The page signed in with `agora hub login` and was trusted with `agora node trust`.
- **The opener.** A stand-in `xdg-open` first in the app's `PATH` logged each address it was given; nothing reached a browser.
- **Clicks.** The page's own, as in the first run: `element.click()`, and mouse events with Ctrl on the terminal's screen, through
  WebKitGTK's remote inspector (`WEBKIT_INSPECTOR_HTTP_SERVER`) with `emulateUserGesture`. P3 ran in the frame's own context: WebKitGTK
  2.52 lists a target per frame, but they answer as the page, so the frame's `<body>` was reached through the inspector's DOM domain
  (`DOM.resolveNode`, then `Runtime.callFunctionOn` with the gesture); it reported `origin` `null`, the opaque frame.
- **Screenshots.** WebKit's own snapshots of the page (`Page.snapshotRect`), in both themes.

**Result:** every row ok, B2 included with the fixed page.

| # | What happened | Result |
|---|---|---|
| L1, L2 | The fake agent echoed `https://example.org/t2886-chat` as a link ([12](../screenshots/desktop-linux-2026-12/12-t2886-chat-link-light.png), [13](../screenshots/desktop-linux-2026-12/13-t2886-chat-link-dark.png)). Two clicks: two `open` lines with that address; the window stayed on the hub's page. A click without a user gesture opened nothing, as in the first run. | ok |
| L3, L4 | `echo https://example.org/t2886-term` in the Shell agent, then two Ctrl+clicks on the link (mouse move, then press and release with Ctrl on the terminal's screen) ([14](../screenshots/desktop-linux-2026-12/14-t2886-terminal-link-light.png)): two `open` lines; the window stayed. The same click without Ctrl opened nothing. | ok |
| L5 | Settings → Agents, a card's repository link: one `open` with the project's page. | ok |
| L6 | `location` set to `https://example.org/`, `file:///etc/hosts`, `http://localhost:<tunnel port>/` and the hub's own `https://127.0.0.1:<hub port>/` and `https://localhost:<hub port>/`, each without and with a user gesture: the window stayed on the hub's page every time, and nothing reached the opener. | ok |
| L7 | `window.open` with `javascript:alert(1)`, a `javascript:` address that would mark its opener, `file:///etc/hosts`, `data:text/html,hi` and `about:blank`, with a user gesture: each returned `null`, the opener was not marked, the inspector listed one page, and nothing reached the opener. | ok |
| P1 | The sample plugin, packed with `scripts/pack-plugin.mjs`, loaded for development with its grants: its frame (`/plugin-frame.html`, `sandbox=allow-scripts`) listed both agents from the hub ([15](../screenshots/desktop-linux-2026-12/15-t2886-plugin-frame-light.png)). | ok |
| P2 | A reload with the plugin's pane open, in each theme: the frame loaded again and listed both agents; the window stayed ([16](../screenshots/desktop-linux-2026-12/16-t2886-plugin-frame-dark.png)). | ok |
| P3 | Links from inside the plugin's frame, with a user gesture. A `target=_blank` link, clicked: nothing opened. `window.open`: `null`. `top.location` set: a `SecurityError`. A plain link to `https://example.org/…`, clicked: the frame stayed on its own page, still drawing the list (the shell refuses a frame's navigation on Linux, so no error page shows, unlike WebView2). Nothing reached the opener for any of them, and the window stayed; the frame has no `allow-popups` or `allow-top-navigation` (ADR-0114). | ok |
| B1 | The Preview pane says previews open in the browser and offers **Open Agora in the browser** ([17](../screenshots/desktop-linux-2026-12/17-t2886-open-in-browser-light.png), [18](../screenshots/desktop-linux-2026-12/18-t2886-open-in-browser-dark.png)). One press: one `open https://127.0.0.1:<hub port>/`, the hub's own address from the app's saved hub; the window stayed. | ok |
| B2 | A second press within a second of the first: no second `open` (the shell's 2 s gap), and no "The app could not open your browser" (the page's fix `1de54f3c7`). A press 13 s after the first opened it again, with no words. | ok |

Notes, no change asked:

1. Partway through the run the window lay under the person's other windows: the page reported `visibilityState` `hidden`, and
   `requestAnimationFrame` stopped, so the terminal drew no rows until it was shown again, while the same terminal drew its history in
   a separate browser on the same hub. A hidden webview pausing its frames is WebKit's normal behaviour, not the app's. For that
   reason the terminal's dark screenshot is the first run's ([04](../screenshots/desktop-linux-2026-12/04-terminal-link-dark.png)).
2. In a pane about 270 px wide, the plugin's title shrinks to "A." beside its "Plugin · development" chip ([17](../screenshots/desktop-linux-2026-12/17-t2886-open-in-browser-light.png)).
   It is the page's pane header, not Linux's; recorded in the follow-ups.
3. Each load still logs that `notification.is_permission_granted` is not allowed and that `ipc:` is refused by `connect-src` (note 1
   of the first run).

## Still to do

For a person at the screen, with real clicks: L1 to L4 (a conversation's link and a terminal link, twice each, to the real default
browser), and **Open Agora in the browser** (B1, B2) once. V1 to V3 of the first run are gone from the app: its Preview pane now offers
only that button.
