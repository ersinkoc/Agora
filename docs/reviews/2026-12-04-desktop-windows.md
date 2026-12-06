# The desktop app on Windows, native checks, 2026-12-04 (roadmap M2.5, t-939)

An agent session (Claude Code, agent-73) on WHITE (Windows 11 Pro 26300) went through the
[macOS checklist](2026-12-01-macos-desktop-checklist.md), with the Windows keys in place of the Mac ones. It drove the desktop app
on the person's desktop, unlocked, with their OK: real clicks, keys and the mouse wheel, sent as the system's input. It follows the
[macOS run](2026-12-03-desktop-macos.md); rows keep its numbers.

How it was run:

- **A test build of its own.** The desktop app was a debug build of `main` at `814bc1775`. That build carried one uncommitted change:
  the fix for finding 1. It had a test identifier (`TAURI_CONFIG` at build), so its saved hub, WebView2 data and settings were apart
  from the person's installed Agora. That app was never touched.
  - Row 9, screenshots 20–22 and row 10d were run again on a debug build at `92673d8cb`. That commit includes t-967's View menu (`38e21f2b9`) and the
    reworked fix.
  - The hub and node were `target/debug/agora.exe`, built the same night. They ran in a scratch home with the hub on `127.0.0.1`, one
    Shell agent and one fake structured agent (`agora-fake-agent --acp`): no real agent, account or token.
- **Watched from outside.** Screenshots are of the app's window only, trimmed to its frame. Links were checked by which window came
  to the front (the default browser, Zen) and its title. The page's address was read through WebView2's debugging port, on the
  scratch build only.
- **Light theme only** in the first run. The second run (links, the plugin frame and the preview, 2026-12-05) ran each row in both
  themes.

**Result:**

- **What works:**
  - Links open in the default browser from a terminal, a conversation and Settings; no page navigation leaves the hub's page.
  - The terminal's keys, copy and paste, Turkish letters, the emoji panel and scrolling.
  - Minimize, maximize, resizing, closing and reopening on the same hub, signed in.
  - Ctrl+K, and Help → Open in Safe Mode.
- **One fix, in review:** a blank window at start on Windows (finding 1). It went to agent-113 first, because it changes the desktop
  navigation policy.
- **Not tried:** notifications. Windows notifications are off for the whole system on this PC.
- **Two wording and UX notes** (finding 2 and the notes).
- **Second run (2026-12-05):** second clicks, `javascript:` and `file:` new windows, the plugin frame and the preview all ok, in both
  themes. It found a web bug that blanks the page at some window widths (finding 3).
- **Third run (2026-12-06, t-2886):** at main, the links, the plugin frame's own links and **Open Agora in the browser** all ok;
  the quick second press's wrong words were fixed in the page before the run, on macOS.

## Start and links

| # | What happened | Result |
|---|---|---|
| 0 | On debug builds from `053a45cef` on, the window stayed blank at start: only its frame and the Help menu ([01](../screenshots/desktop-windows-2026-12/01-blank-window.png)). Finding 1. With the fix, it opens the connect screen and then the hub's page ([20](../screenshots/desktop-windows-2026-12/20-fixed-build.png)). | no, fixed in review |
| 10a | In the Shell agent's terminal, <kbd>Ctrl</kbd>+click on `https://example.org/…` opened it in the default browser, and the app stayed on the hub's page ([02](../screenshots/desktop-windows-2026-12/02-terminal-link.png)). A plain click does nothing, by design (`terminal/renderer.ts`). | ok |
| 10b | A link in the fake agent's reply, clicked: the browser came to the front with that page; the app stayed where it was ([03](../screenshots/desktop-windows-2026-12/03-chat-link.png)). | ok |
| 10c | Settings → Agents, a card's Repository link: the project's page opened in the browser ([04](../screenshots/desktop-windows-2026-12/04-settings-link.png)). | ok |
| 10d | The page itself tried to leave several times, and the window stayed on the hub's page each time ([05](../screenshots/desktop-windows-2026-12/05-after-navigations.png)). It tried by setting `location` to a web address, a `file:` path, the hub under `localhost`, and the hub's own port without the tunnel, and by posting a form to a web address. `window.open` went to the browser and made no window. The same held on the build with the reworked fix. | ok |

## Terminal

| # | What happened | Result |
|---|---|---|
| 1 | `echo typed-öüÖÜ` from the keyboard (Turkish Q layout) and `echo pasted-t939-çğış` pasted: every letter was shown and echoed back as typed ([11](../screenshots/desktop-windows-2026-12/11-paste-turkish.png)). | ok |
| 2 | The emoji panel (<kbd>Win</kbd>+<kbd>.</kbd>) opened next to the cursor. Enter put one emoji in, and it echoed back once ([14](../screenshots/desktop-windows-2026-12/14-emoji-panel.png)). Dead keys were not tried (no such layout here). | ok |
| 3 | Not tried: no Japanese or Chinese input method is installed on this PC, and adding one changes the system's settings. | open |
| 4 | After 150 lines, the mouse wheel scrolled back through the history and **Jump to latest** appeared ([06](../screenshots/desktop-windows-2026-12/06-wheel-scroll.png)). A key typed while scrolled up brought the view back to the bottom ([07](../screenshots/desktop-windows-2026-12/07-key-back-to-bottom.png)). | ok |
| 5 | Copying a selection ([10](../screenshots/desktop-windows-2026-12/10-selection.png)) works with <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>. Pasting works with <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> and <kbd>Shift</kbd>+<kbd>Insert</kbd>. These are the documented keys (`docs/ux/keybindings.md`). <kbd>Ctrl</kbd>+<kbd>C</kbd> with a selection goes to the program, and <kbd>Ctrl</kbd>+<kbd>V</kbd> reaches cmd as `^V`, by design (note 1). A two-line paste ran its first line at once, in cmd and in PowerShell 7 alike ([12](../screenshots/desktop-windows-2026-12/12-ctrl-left-multiline-paste.png), [13](../screenshots/desktop-windows-2026-12/13-multiline-paste-powershell.png)). Finding 2. | no (finding 2) |
| 6 | <kbd>Ctrl</kbd>+<kbd>←</kbd> twice on a typed line moved back two words (`echo one Xtwo three`, [12](../screenshots/desktop-windows-2026-12/12-ctrl-left-multiline-paste.png)). <kbd>↑</kbd> brought back the last command ([08](../screenshots/desktop-windows-2026-12/08-up-arrow.png)). <kbd>Ctrl</kbd>+<kbd>C</kbd> stopped `ping -t` ([09](../screenshots/desktop-windows-2026-12/09-ctrl-c.png)). | ok |

## Chat, page and window

| # | What happened | Result |
|---|---|---|
| 7 | Not tried with an input method (row 3). | open |
| 8 | <kbd>Ctrl</kbd>+<kbd>K</kbd> opened the command search ([17](../screenshots/desktop-windows-2026-12/17-ctrl-k.png)). | ok |
| 9 | At `814bc1775`, nothing zoomed the page: <kbd>Ctrl</kbd>+<kbd>=</kbd>, <kbd>Ctrl</kbd>+<kbd>-</kbd>, <kbd>Ctrl</kbd>+<kbd>0</kbd>, numpad <kbd>+</kbd> or <kbd>Ctrl</kbd>+wheel. At `92673d8cb`, t-967's **View** menu has Zoom In, Zoom Out and Actual Size ([21](../screenshots/desktop-windows-2026-12/21-view-menu.png)), and Zoom In made the page 110 % ([22](../screenshots/desktop-windows-2026-12/22-zoomed-110.png)). On Windows these items have no keys (`zoom.rs` gives them to macOS's <kbd>⌘</kbd> only), so the keys above still do nothing. | ok (menu) |
| 11 | The menu bar has **Help → Open in Safe Mode** ([18](../screenshots/desktop-windows-2026-12/18-help-menu.png)), and from `38e21f2b9` the **View** menu (row 9). | ok |
| 12 | Minimize and restore brought the window back at the same place and size. Maximize filled the screen and the terminal took the new size. | ok |
| 13 | <kbd>F11</kbd> does nothing. Windows has no standard full-screen key for an app's window; maximize (row 12) is the way. | ok |
| 14 | Resized to 900×640, the window turns to the narrow layout: the agents above, the tabs below, and **Needs you** as a drawer over the right half ([15](../screenshots/desktop-windows-2026-12/15-resized-900.png)). With the drawer closed, the terminal takes the full width ([16](../screenshots/desktop-windows-2026-12/16-resized-900-panel-closed.png)). Closed with the frame's ✕, the app ended; started again, it opened on the same hub, signed in, with the same tabs. The size and place were not kept, as on macOS (no window-state plugin yet). | ok |
| 15 | Help → **Open in Safe Mode** ended the app and started it again with `--safe`. The page's address has `?safe`, and the bar says safe mode is on, with no plugins and the built-in theme, with **Leave safe mode**. That first safe-mode copy later ended while the session was waiting for the person, with no log line saying why; a second run stayed up for two minutes and more. | ok |

## Notifications

| # | What happened | Result |
|---|---|---|
| 16–18 | Not tried. The switch **Settings → App notifications → Show notifications** turns on and shows its two kinds ([19](../screenshots/desktop-windows-2026-12/19-app-notifications.png)). But notifications are off for the whole system on this PC (`PushNotifications\ToastEnabled = 0`). Set to 1 for a few minutes with the person's OK, Windows still reported the sender as `DisabledForUser`, so no notification could show; the value was set back to 0. The switch on Windows' own Settings page was not used. Also, a build run from `target\debug` posts its notifications as Windows PowerShell's app id: the notification plugin sets the app's own identifier only outside `target\debug` and `target\release`, and notify-rust then falls back to `Toast::POWERSHELL_APP_ID`. An installed build uses its own identifier. To be tried with notifications on, by the person or at the next run. | open |

## Links, the plugin frame and the preview (2026-12-05, second run)

The rest of the [links checklist](2026-12-04-desktop-links-checklist.md), its rows kept, run by agent-73 with the person's OK.

How it was run:

- **The build.** A debug build of the desktop app at `d07652c07`, with a test identifier (`dev.agora.desktop.t2273`, through
  `TAURI_CONFIG`). Its webview data and saved hub were deleted afterwards.
- **The scratch setup.** `target/debug/agora.exe` and the page (`apps/web/dist`) from the same commit, in a scratch home: a hub on
  `127.0.0.1`, one Shell agent and one fake structured agent (`agora-fake-agent --acp`). No real agent, account or token.
- **Clicks.** Links were clicked for real, as the system's mouse and keys. The rest used the page's own clicks through WebView2's
  debugging port.
- **Watching the opener.** Each address the app hands to the system's opener starts `rundll32` (`agora_platform::open_url`), so a
  watcher logged each new `rundll32` around a click. Each one ended before its parent and command line could be read, so it is tied to
  the click by its timing only. The run also checked which window came to the front: the default browser and its title, or the app.
  Late in the run the person was using other windows, so from then on only the watcher and the page's own address count.
- **Screenshots.** Of the page only, in both themes.

| # | What happened | Result |
|---|---|---|
| L2 | A link in the fake agent's reply ([23](../screenshots/desktop-windows-2026-12/23-chat-link-light.png), [24](../screenshots/desktop-windows-2026-12/24-chat-link-dark.png)), clicked again and again; the app stayed on the hub's page after every click. In light: three clicks, each bringing the browser to the front, with that page after the first and third. After the second its front tab was another one, and only the third ran under the watcher: one `rundll32`. In dark, in a narrow pane where the link wraps over two lines: two clicks on its first line, each with one `rundll32` and the browser in front with that page. A click between those lines opened nothing, as on any page. | ok |
| L4 | Two <kbd>Ctrl</kbd>+clicks on `https://example.org/…` echoed in the Shell agent's terminal (cmd), in each theme. Each click started one `rundll32`, the browser came to the front, and the app stayed ([25](../screenshots/desktop-windows-2026-12/25-terminal-link-light.png), [26](../screenshots/desktop-windows-2026-12/26-terminal-link-dark.png)). | ok |
| L7 | `window.open` with `javascript:alert(1)`, with a `javascript:` address that would mark its opener, and with `file:///C:/Windows/win.ini`. Each returned `null`. No page or dialog appeared, the opener was not marked, no `rundll32` started, and the window stayed on the hub's page. | ok |
| P1 | The sample plugin, packed with `scripts/pack-plugin.mjs` and loaded for development with its grants (as the macOS run did). Its frame loaded (`/plugin-frame.html`, `sandbox=allow-scripts`) and listed both agents from the hub, in both themes ([27](../screenshots/desktop-windows-2026-12/27-plugin-frame-light.png), [28](../screenshots/desktop-windows-2026-12/28-plugin-frame-dark.png)). | ok |
| P2 | A reload with the plugin's pane open. The main page and `/plugin-frame.html` loaded again, both rows came back, and the window stayed on the hub's page. | ok |
| V1 | A scratch `python -m http.server 18395 --bind 127.0.0.1`, opened from the Preview pane, in each theme. The pane says this window cannot reach the preview's own port, with no "Opening the preview…" under it ([29](../screenshots/desktop-windows-2026-12/29-preview-refused-light.png), [30](../screenshots/desktop-windows-2026-12/30-preview-refused-dark.png)). In light, the watcher saw no `rundll32` and the app kept the front. In both, the page's address stayed the hub's and no page opened. First the node had to trust the app's device (`agora node trust --from-hub`): before that, the pane said the machine does not trust this device. | ok |
| V2 | **Open in a new tab**, once as a page click and once as a real click. Nothing opened: no `rundll32`, no page. The window stayed and kept the front. | ok |
| V3 | **Close**: the pane went back to "No previews are open". The scratch server was stopped. | ok |

The refusal's words still tell the person to open their Agora at its own address and port, which the app cannot do; the macOS run
found the same. That is the follow-up "The desktop app shows no preview".

## Links, the plugin frame and opening Agora in the browser (2026-12-06, third run)

t-2886's Windows half: the [links checklist](2026-12-04-desktop-links-checklist.md) again, in the app built at main (`29d350604`,
with ADR-0048 Amendment B's **Open Agora in the browser**), run by agent-73 with the person's OK. The
[macOS run](2026-12-03-desktop-macos.md#links-the-plugin-frame-and-opening-agora-in-the-browser-2026-12-05-twelfth-run) is its twin.

How it was run:

- **The build.** A debug build of the desktop app with a test identifier (`dev.agora.desktop.t2886`, through `TAURI_CONFIG`). Its
  webview data and saved hub were deleted afterwards.
- **The scratch setup.** `target/debug/agora.exe` from the same commit, in a scratch home: a hub on `127.0.0.1`, one Shell agent and
  one fake structured agent (`agora-fake-agent --acp`). No real agent, account or token.
- **The page.** The hub served the page (`apps/web/dist`) built at the same commit: Amendment B's pane, but not `1de54f3c7`, the
  page's later fix for B2 found on macOS. A page rebuilt at main could not be run, as the scratch processes stopped (below).
- **Clicks.** L2 used real clicks. The person was using the screen during the run, so every row after it used the page's own clicks,
  through WebView2's debugging port.
- **Watching the opener.** As in the second run, a watcher logged each new `rundll32`, the opener `agora_platform::open_url` starts.
  Each one ended before its command line could be read.
- **The scratch processes stopped by themselves.** The scratch hub, node and app (all built under `target/debug`) were stopped three
  times, each a few minutes after they started. Nothing was logged as a crash, and nothing was rebuilt. The installed node and app ran
  on, and the other agents on this machine said they had stopped nothing. Rows B1 and B2 come from the one run between two stops.

| # | What happened | Result |
|---|---|---|
| L2 | A link in the fake agent's reply, two real clicks: each started one `rundll32` and brought the browser to the front; the app stayed on the hub's page. | ok |
| L4 | `echo https://example.org/…` in the Shell agent (cmd), then two <kbd>Ctrl</kbd>+clicks on the terminal's screen as page events: two `rundll32`; the window stayed. Real clicks were tried first but missed the link, as the pointer and the layout moved under them while the person used the screen. | ok |
| L7 | `window.open` with `javascript:alert(1)`, with a `javascript:` address that would mark its opener, and with `file:///C:/Windows/win.ini`. Each returned `null`. No page or dialog appeared, the opener was not marked, no `rundll32` started, and the window stayed on the hub's page. | ok |
| P1 | The sample plugin, packed with `scripts/pack-plugin.mjs` and loaded for development with its grants, in each theme. Its frame (`/plugin-frame.html`, `sandbox=allow-scripts`) listed both agents from the hub. | ok |
| P2 | A reload with the plugin's pane open: the frame loaded again with both rows, and the window stayed. | ok |
| P3 | Links from inside the plugin's frame, run in the frame. A `target=_blank` link, clicked: nothing opened. `window.open`: `null`. A plain link to `https://example.org/…`, clicked: the frame's own load was refused, and the frame showed the webview's error page while the window stayed on the hub's page. No `rundll32` started for any of them; the frame has no `allow-popups` or `allow-top-navigation` (ADR-0114). | ok |
| B1 | The Preview pane says previews open in the browser and offers **Open Agora in the browser**, with no form and no frame ([31](../screenshots/desktop-windows-2026-12/31-preview-browser-light.png)). One press: one `rundll32`. The window stayed on the hub's page. | ok |
| B2 | A second press 0.35 s later: no second `rundll32` (the shell's 2 s gap). A press 3 s after the first started one `rundll32` again. That page is older than `1de54f3c7`, so it said "The app could not open your browser" after the quick press, as macOS found before its fix. | ok (shell) |

B2 with the fixed page was not run in the app here. `apps/web/src/net/desktopBrowser.test.ts` covers that page's answer to `busy`.
Not run either: the command from safe mode, from an app with no saved hub (`refused`), and the dark theme for B1 and B2.

## Findings

1. **The window stays blank at start on Windows.** Seen on debug builds from `053a45cef` on; the installed 0.3.52 was not tried.
   - Since `053a45cef` (t-832), the window keeps the address it reports when it is made as the app's own origin.
   - WebView2 reports `about:blank` at that point, so the shell's own screen (`http://tauri.localhost/`) was refused as a navigation.
     The window stayed empty.
   - The fix is in `nav.rs`, with `main.rs` calling it. Only an address of the shell's own forms becomes the origin: from the
     window's report, or from the first load of the shell's screen when the origin is not yet known. Anything else before that first
     load is decided as before.
   - Tests cover the Windows start and every other address before the first load. They fail without the fix.
   - The fix was sent to agent-113 for review (a navigation-policy change) and is not on `main` yet. macOS and Linux report the
     shell's address at that point, so they were not affected.
2. **A multi-line paste runs line by line in cmd and PowerShell.**
   - Neither shell turns on bracketed paste through the Windows console, so each line break is an Enter.
   - Windows Terminal and VS Code ask before pasting more than one line.
   - Suggested: ask before pasting several lines when the program has not turned on bracketed paste.
   - It is not Windows-only code (`apps/web/src/terminal`), but it shows most on Windows, whose shells never ask for bracketed
     paste.

3. **At some window widths, a saved layout blanks the page on every load (not Windows-only).** Seen in this app during the second run,
   then also in Edge (headless) on the same hub. The layout is a split whose tab group holds both Preview and an agent pane.
   - Blank at 1150, 1180, 1200, 1240 and 1260 px wide; fine at 1000, 1100, 1220, 1280 and 1400. The same tab group without the split
     was fine at 1200 and 1280, the only widths tried. The theme makes no difference.
   - React stops with error #185 (maximum update depth). The update comes from `TabStrip`'s measure (`apps/web/src/layout/TabStrip.tsx`),
     at its `setHiddenIds` call.
   - The layout stays saved, so each reload is blank again until it is changed by hand.
   - Sent to agent-191; the fix is card t-2276 (blackview/agent-113), to be checked again at those widths.

Notes, no change asked:

1. A Windows user may try <kbd>Ctrl</kbd>+<kbd>V</kbd> first, as Windows Terminal pastes with it. Here it sends `^V` to the program,
   as on Linux terminals, and the documented keys work.
2. The **Confirm your Agora's address** card comes back at every start after **Not now**.
3. At 900×640 the terminal gets few rows: the agents list takes the upper half of the window.
4. The app's sign-in was listed as **Edge on Windows** in Where you're signed in. From `07187e9d4` (t-967) it says Desktop app; not
   seen on screen here.

## Still to do

Row 0's fix (after review), rows 3 and 7 (an input method), rows 16–18 (notifications on), and the dark theme for rows 1–15.
