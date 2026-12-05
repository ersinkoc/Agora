# 2026-12-04: the desktop app's links, plugin frame and preview, checklist for Linux and Windows

The rest of the follow-up "Run the desktop app's links on each system" (t-832 desktop audit). macOS is done: the
[fifth run](2026-12-03-desktop-macos.md#links-the-plugin-frame-and-the-preview-2026-12-04-fifth-run) is the template, and Windows
did part of it in [its run](2026-12-04-desktop-windows.md#start-and-links) (rows 10a to 10d) and the rest
[on 2026-12-05](2026-12-04-desktop-windows.md#links-the-plugin-frame-and-the-preview-2026-12-05-second-run). Linux ran every row on
2026-12-05 ([review](2026-12-05-desktop-linux.md)). Each row is one action and what should
happen. Write **ok**, **no** (with a few words), or **skip** in the system's column, then fold the results into that system's review
and the follow-up.

**The rules under test** (`apps/desktop/src-tauri/src/nav.rs`; the mock runtime tests them as decisions only):

- The window goes only to the hub's page through the current tunnel (`http://127.0.0.1:<the tunnel's port>`) and to the shell's own
  screen (`decide`, `place`). Any other navigation of the window goes nowhere.
- A new window (`target="_blank"`, `window.open`) never opens in the app. An `http` or `https` address goes to the system's opener
  (the default browser); anything else is dropped (`on_new_window` in `main.rs`).
- `NEW_WINDOW_LINKS` turns a plain click on a `target="_blank"` link into `window.open`, because the webview asks the navigation rule
  first and would drop the click (t-395 F4, seen on WKWebView; wry asks the same way on WebKitGTK). On WebView2 such a click was seen
  to open (Windows row 10b).
- On macOS and Linux the webview asks the navigation rule about a frame's navigation too, so the plugin frame (`/plugin-frame.html`,
  same origin) must still load. WebView2 does not ask about frames.
- The preview: in the app every entry is refused with `no_origin` (the decision "The desktop app shows no preview" in
  [decisions](../backlog/decisions.md)). Here the pane must say so, show no endless "Opening the preview…", and open nothing.

**Before you start.**

- Build the app from main (`apps/desktop`, a debug build is enough) with a test identifier, so its saved hub and webview data stay
  apart from an installed Agora. Write the commit in the result.
- A scratch home: hub and node from the same build on `127.0.0.1`, one Shell agent and one fake structured agent
  (`agora-fake-agent --acp`). No real agent, account or token. Never the machine's own Agora.
- Optionally, stand in for the opener so each opened address is logged rather than shown. On Linux, put a script named `xdg-open`
  first in the app's `PATH`. On Windows, watch which window comes to the front and its title, as the Windows run did.
- Screen: unlocked (real clicks). A click the page makes itself (`element.click()` through a debugging port) takes the same path through
  `NEW_WINDOW_LINKS` and counts when real clicks cannot be sent. Say which was used.
  On Linux such a click needs a user gesture (WebKitGTK's remote inspector, `WEBKIT_INSPECTOR_HTTP_SERVER`, evaluating with
  `emulateUserGesture`): without one WebKitGTK blocks the new window before the shell is asked, and nothing opens.

## Links

| # | Do | Expected | Linux (WebKitGTK) | Windows (WebView2) |
|---|---|---|---|---|
| L1 | Ask the fake structured agent for a reply with a link (`https://example.org/…`) and click it. | The default browser opens that address; the app stays on the hub's page. | ok (page click, 2026-12-05) | ok (row 10b) |
| L2 | Click the same link again. | It opens again (a second `open`), and the app still stays. | ok (page click) | ok (2026-12-05) |
| L3 | In the Shell agent's terminal, `echo https://example.org/term`, then open the link (Ctrl+click on Linux and Windows). | The browser opens it; the app stays. | ok (page click) | ok (row 10a) |
| L4 | Open the same terminal link again. | It opens again; the app stays. | ok (page click) | ok (2026-12-05) |
| L5 | Settings → Agents, a card's Repository link. | The browser opens the project's page. | ok | ok (row 10c) |
| L6 | From the page's console or debugging port, set `location` to `https://example.org/`, then to `file:///etc/hosts` (on Windows `file:///C:/Windows/win.ini`), then to the hub under `localhost:<tunnel port>`, then to the hub's own port. | The window stays on the hub's page each time; nothing opens. | ok | ok (row 10d) |
| L7 | `window.open("javascript:alert(1)")` and `window.open("file:///…")`. | Nothing opens, in the app or the browser. | ok | ok (2026-12-05) |

## The plugin frame

| # | Do | Expected | Linux | Windows |
|---|---|---|---|---|
| P1 | Load the sample plugin for development with its grants (pack it with `scripts/pack-plugin.mjs`; the fifth run seeded `agora.plugins.dev.v1`, `agora.plugins.grants.v1` and `agora.workspace.v1` in the page's storage), then open its pane. | Its frame loads (`/plugin-frame.html`, `sandbox=allow-scripts`) and shows the agent list from the hub. | **no**: the frame stays empty ([finding 1](2026-12-05-desktop-linux.md#findings)) | ok (2026-12-05) |
| P2 | Reload the page with the plugin's pane open. | The frame loads again; the window stays on the hub's page. | ok, but the frame is empty ([finding 1](2026-12-05-desktop-linux.md#findings)) | ok (2026-12-05) |

## The preview

| # | Do | Expected | Linux | Windows |
|---|---|---|---|---|
| V1 | Start a scratch web server on loopback (`python3 -m http.server 18395 --bind 127.0.0.1`), then in the Preview pane open that port on this machine. | The pane says the window cannot reach the preview's port (`no_origin`), and no "Opening the preview…" stays under it. Nothing opens in the browser; the window stays. | ok | ok (2026-12-05) |
| V2 | The pane's **Open in a new tab**. | Nothing opens (the shell drops the blank window it asks for), and the window stays. | ok | ok (2026-12-05) |
| V3 | Close the preview, and stop the scratch server. | The pane goes back to "No preview is open". | ok | ok (2026-12-05) |

**After.** Stop what the run started (the app, the scratch hub and node with `agora down --agents` in the scratch home, the web
server). Put the commit, the rows and any **no** in that system's review, update the follow-up's "left:" list, and turn each **no** into
a fix or a follow-up.
