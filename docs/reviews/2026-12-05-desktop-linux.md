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

## Still to do

For a person at the screen, with real clicks: L1 to L4 (a conversation's link and a terminal link, twice each, to the real default
browser), and V2 once.
