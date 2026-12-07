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
| 10 | The title bar | a native 32 px bar above the shell's 44 px top bar: no overlap, and dragging it works, but the traffic lights are not beside the icon bar, and with the page on Dark and macOS on Light the bar stays light | drawn over the page ([ADR-0048 Amendment D](../adr/0048-desktop-app-is-a-thin-tauri-shell.md)): the page's viewport is the whole window (800 of 800 px), the shell's top bar starts at 0 with 92 px left free for the buttons, and its empty parts are the drag area; at an unlocked Mac (real mouse events) the buttons sit at the top bar's start, before the mark, in both themes (centred in its 44 px since the 0.3.60 check: at first they sat 9 pt above its middle, see below); a drag from the top bar's empty part moved the window by exactly the pointer's 120 × 70, one that starts on its search field did not move it, a click there still opens the palette, and a double-click zoomed the window to 1710 × 1021 and a second put it back | ok |
| 11 | Copy and paste in a terminal and in a field (Edit menu and ⌘C/⌘V) | | real keys: ⌘C copied a word selected on the page (the clipboard held it) and ⌘V put it in the palette's field; in a terminal ⌘V ran a pasted command and ⌘C copied its selected output | ok |
| 12 | A right-click where the page has no menu of its own, and on a tab (the page's menu, t-3729) | | a real right-click on the page's text opens the system's own menu (Look Up, Translate, Copy, Share, Services). On a tab's name it also did: WebKit selects the word under the pointer before the menu event, and the page took that word for text the person selected. Now the selection as it was at the press decides: a right-click on a tab's name opens the tab's menu (and the word's highlight goes), and on text selected before the press the system's Copy menu still opens | ok |
| 13 | The window's grants (Amendment D) | | from the tunnel's page `start_dragging` and `internal_toggle_maximize` answer (the zoom went to 1710 × 1021 and back); `set_size`, `set_position`, `minimize` and `close` are refused by the ACL; the connect screen may drag only | ok |
| 14 | A plugin's frame | | a real plugin frame (the hub's `plugin-frame.html`, sandboxed) with a probe ahead of its loader: origin `null`, no `__TAURI_INTERNALS__`, its raw `ipc://` request fails under its policy, and the window does not move | ok |
| 15 | The values and the zoom | | 44 and 92 px at 100 % (84 px before the 0.3.60 check); 40 and 83.64 px at 110 % (still 44 and 92 points); an older page (the old frame, the connect screen) starts 44 px down and its frame is 756 px tall, so its bottom stays in view | ok; under zoom the shell's top bar keeps 44 CSS px, so the buttons sit a little above its middle |
| 16 | Full screen, and `start_dragging` with no button held | | the values become 0 in full screen (by the code; the locked screen does not enter full screen); with no button held `start_dragging` answers and the window stays where it is, but the mouse cannot move behind the lock; at an unlocked Mac: in full screen the values are 0, the buttons are gone and the top bar starts at its own 16 px, and out of it they are 44 and 92 px again; the page called `start_dragging` with no button held, then the pointer moved 200 × 120 with no button and then clicked: the window stayed where it was (0 × 0), so no 500 ms guard is needed | ok |

## What changed

- `apps/desktop/src-tauri/src/menu.rs`, `main.rs`: File holds Close Pane (⌘W), Reopen Closed Tab (⇧⌘T) and Close Window (⇧⌘W). The
  first two and Settings… run the page's own command through `window.__agoraCommand`, as a drop calls `window.__agoraDrop`.
- `apps/web/src/net/desktopCommand.ts`: that hook, in the desktop app only, for `layout.close-pane`, `layout.reopen` and `go.settings`.
- `apps/web/src/design/app.css`: the page's Reduced motion zeroes the duration tokens too, as the system's setting does.
- Amendment D (rows 10, 13 to 16): `apps/desktop/src-tauri/src/titlebar.rs` and `main.rs` (the overlay title bar, the page's
  variables and their updates for the zoom and full screen, the two grants pinned to the tunnel's origin, the connect screen's own
  grant), `apps/desktop/ui` (the connect screen's strip), and in the web lane `apps/web/src/shell/{Shell.tsx,shell.css}` (the drag area
  and the room for the buttons).
- `locales/{en,tr}/desktop.ftl`, the desktop README, `docs/ux/keybindings.md`, `docs/manual/keys.md`.

## The 0.3.60 check (2026-12-07, mac/agent-67)

- **The buttons were not centred.** Read from the window's own buttons (Accessibility frames, macOS 27): the inset (16, 15) put their
  top at 5 pt and their middle at 13 pt, 9 pt above the top bar's middle. The `y` of Tauri's `traffic_light_position` is not the room
  above the buttons: the window makes the title bar's container the button's height plus `y` tall, and the button keeps its place 10 pt
  above that container's bottom. On macOS 27 a button is 16 pt, and the next is 23 pt on. The inset is now (16, 24), so the buttons'
  top is at 14 pt and their middle at 22 pt, measured the same way in a rebuilt app, and the room left for them is 92 pt
  (`titlebar.rs`).
- **A window as narrow as a phone** shows the phone's top bar, fixed at the window's top. The buttons lay over its mark and title, and the
  window had nothing to move it by. Now the bar is the band's height, clears the buttons (`--agora-traffic-lights-width`) and moves the
  window from anywhere but its controls (`data-tauri-drag-region="deep"`, in the Mac app only). In a rebuilt app at 390 pt the buttons
  sit in the bar, level with the mark and the title.

## Left

- Row 8 (the system's reduced-motion switch): a person at an unlocked Mac.
- Under the shell, `#/device` (links, an older desktop app's ⌘,) drew the old Settings page: fixed in 088a57780 (t-3703), which opens
  the Settings place for it.
