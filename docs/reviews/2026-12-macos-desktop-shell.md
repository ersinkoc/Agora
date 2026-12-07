# The window shell in the macOS desktop app (t-3844)

Date: 2026-12-07. By agent-67 on the mac machine (macOS 27, Apple silicon). The app was built from main with the shell on
(`agora.shell=on`), against a scratch hub and node; the app ran with its in-app test driver (a local build only, never committed).
The screen was locked, so the app was never the active app: menu keys were sent through `NSApplication.sendEvent` as AppKit routes
them, page clicks through the page, and the pictures are the window's own snapshots, which draw the page but not the native title bar
(the light strip at their bottom is the title bar's height). The rows marked "needs an unlocked Mac" wait for a person.

## Results

| # | Check | Before (81efd2538) | Now | Result |
|---|-------|--------------------|-----|--------|
| 1 | ⌘W with a terminal in focus | File → Close Window took ⌘W: the page never saw it, and the window would hide | File → Close Pane (⌘W) closed the pane in focus; the window stayed | ok |
| 2 | ⇧⌘T | reached the page as Meta+Shift+T, which no command had (only Ctrl+Shift+T) | File → Reopen Closed Tab (⇧⌘T) opened the closed tab again | ok |
| 3 | Close Window | ⌘W | ⇧⌘W and the menu item hid the window; both tabs stayed. On the connect screen ⌘W closes the window | ok |
| 4 | ⌘, | set `#/device`, which under the shell drew the old Settings page, outside the shell | opens the shell's Settings place (the page's `go.settings`); an older hub's page still gets `#/device` | ok |
| 5 | ⌘K | the palette | the palette, unchanged | ok |
| 6 | The menu bar | App (About, Settings ⌘,, Services, Hide, Hide Others, Show All, Quit), File, Edit (Undo to Select All, and the system's AutoFill, Dictation, Emoji & Symbols), View (zoom, full screen), Window (Minimize, Zoom, Bring All to Front, the window), Help (Open in Safe Mode) | the same, with File as row 1 to 3 | ok |
| 7 | The page's own Motion: Reduced | the shell's side panel and badges still moved (0.2 s, measured) | 0 s, as with the system's reduced-motion setting | ok |
| 8 | The system's reduced-motion setting | the page's motion tokens are 0 under `prefers-reduced-motion: reduce`, and the shell's animations run only under `no-preference` | unchanged | ok by the stylesheet; the switch itself needs an unlocked Mac |
| 9 | Dark and light | the page follows the system or its own choice ([agents, light](../screenshots/t3844-desktop-agents-light.png), [dark](../screenshots/t3844-desktop-agents-dark.png); [Settings, light](../screenshots/t3844-desktop-settings-light.png), [dark](../screenshots/t3844-desktop-settings-dark.png)) | unchanged | ok for the page; see row 10 |
| 10 | The title bar | a native 32 px bar above the shell's 44 px top bar: no overlap, and dragging it works, but the traffic lights are not beside the icon bar, and with the page on Dark and macOS on Light the bar stays light | unchanged | waits on [ADR-0048 Amendment D](../adr/0048-desktop-app-is-a-thin-tauri-shell.md) (Proposed) |
| 11 | Copy and paste in a terminal and in a field (Edit menu and ⌘C/⌘V) | | | needs an unlocked Mac |
| 12 | A right-click where the page has no menu of its own, and on a tab (the page's menu, t-3729) | | | needs an unlocked Mac |

## What changed

- `apps/desktop/src-tauri/src/menu.rs`, `main.rs`: File holds Close Pane (⌘W), Reopen Closed Tab (⇧⌘T) and Close Window (⇧⌘W). The
  first two and Settings… run the page's own command through `window.__agoraCommand`, as a drop calls `window.__agoraDrop`.
- `apps/web/src/net/desktopCommand.ts`: that hook, in the desktop app only, for `layout.close-pane`, `layout.reopen` and `go.settings`.
- `apps/web/src/design/app.css`: the page's Reduced motion zeroes the duration tokens too, as the system's setting does.
- `locales/{en,tr}/desktop.ftl`, the desktop README, `docs/ux/keybindings.md`, `docs/manual/keys.md`.

## Left

- Row 10: the maintainer's decision on ADR-0048 Amendment D; then the overlay title bar, its drag area and the page's insets.
- Rows 8, 11 and 12, and row 10's pictures: a person at an unlocked Mac.
- Under the shell, `#/device` (links, an older desktop app's ⌘,) still draws the old Settings page: in
  [follow-ups](../backlog/follow-ups.md), for t-3703 S5.
