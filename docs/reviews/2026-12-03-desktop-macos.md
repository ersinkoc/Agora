# The desktop app on macOS, native checks, 2026-12-03 and 04 (roadmap M2.5, t-395)

An agent session (Claude Code) on the macOS machine went through the
[ten-minute checklist](2026-12-01-macos-desktop-checklist.md) on the desktop app built from `main` at `f74be9a6` (release
**0.3.52**; the second run, on 2026-12-04, with the shell built from `6c8d8bfec`, whose desktop code is the same), packed as
`Agora.app` and signed ad hoc. It builds on mac/agent-59's automated t-830 run (build, Clippy and tests on
0.3.51), which could not drive the app's window.

How it was run, and where that differs from a person at a Mac:

- **A test bundle of its own.** The app's identifier was changed to a test one, so its saved hub, its WebKit storage and its
  notification permission were apart from any Agora the person uses. Its hub and node ran in a scratch home on `127.0.0.1`, with one
  Shell agent and one fake structured agent (`agora-fake-agent --acp`): no real agent, account or token.
- **Driven from inside.** A small driver, compiled into this test build only and never committed, read commands on standard input and
  ran them on the app's main thread: AppKit events for the mouse and keys, the menus' own items, the window's own calls, and script in
  the page for reading what it shows. Links were caught by a stand-in `open` on the app's `PATH` that only writes the address down.
- **The screen was locked for both runs.** A locked Mac lets no app become active, so the window never had key focus. Even so:
  - A field the page focuses by itself takes keys and the input method's text. The driver sends them to the window and to its
    first responder, as AppKit does.
  - The page counts as hidden and draws nothing. The driver turns WebKit's window-occlusion check off.
  - Screenshots come from WebKit's own snapshot of the page.
  - What a locked Mac does not allow: clicks and drags in the page, the clipboard, the Edit menu acting on the page, full screen,
    WebKit's trackpad momentum, and notification permission.
  - Those rows are marked **open**. They wait for an unlocked Mac (the driver again, or the maintainer with the checklist).
- **A real input method was not used.** The dead key, the emoji picker and the Japanese input method were played as the calls they
  make (`setMarkedText`, then `insertText`). The Enter that a real input method takes to confirm a word cannot be played that way.

**Result so far.**
- **Works:** typing (Turkish letters, a dead key, an emoji, a Japanese word), scrolling the history, <kbd>⌃</kbd><kbd>C</kbd>,
  <kbd>⌘</kbd><kbd>K</kbd>, the menus, minimize and hide, resizing (the terminal follows), quitting and reopening on the same hub,
  Help → Open in Safe Mode, and links handed to the default browser.
- **Worth fixing, none of it macOS-only:**
  - A busy loopback port moves the app to a new one for good, and so signs the person out (finding 1).
  - The zoom keys do nothing (finding 2).
  - <kbd>⌥</kbd><kbd>←</kbd> prints stray characters in a default zsh (finding 3).
- All three went to agent-113 for the board. Finding 1 is to be fixed on blackview. The two wording notes go to the window-polish
  batch.

## Terminal

| # | What happened | Result |
|---|---|---|
| 1 | `echo şğüıİöç ÇĞÜ` showed every letter as typed and was echoed back the same. The shell got exactly the UTF-8 bytes typed. | ok |
| 2 | The dead key (`´` marked, then `é`) and an emoji, as the input method sends them: `é` once, the emoji once, the cursor after it. The shell got `é😀` and nothing else. | ok |
| 3 | `にほん` marked shows inline at the cursor, underlined as a composition. Choosing `日本` puts it in once and does not run the line. Not tried: the candidate window's place and the confirming Enter (a real input method). | ok (in part) |
| 4 | After `seq 1 400`, a two-finger swipe (began, changed, ended) scrolled up through the history, and a typed key brought the view back to the bottom. Momentum could not be seen: WebKit makes its own momentum from the display's frames, and the page got no wheel events from it behind the lock. | ok (in part) |
| 5 | Not tried: neither a drag nor the clipboard reaches the page while the app cannot become active (the Edit menu's Copy and Paste have no key window to act on). | open |
| 6 | <kbd>⌃</kbd><kbd>C</kbd> stopped `sleep 30` at once. <kbd>⌥</kbd><kbd>←</kbd> did not move by word in zsh: it printed `;3D` into the line. Finding 3. | no |

## Chat and page

| # | What happened | Result |
|---|---|---|
| 7 | In the composer, a word from the input method (`日本語`) did not send; a second Enter sent it. The composer also holds an Enter that comes within 80 ms of the word ending (as WebKit orders it), so it does not send. The real input method's Enter is still to be tried. | ok (in part) |
| 8 | <kbd>⌘</kbd><kbd>K</kbd> opened the command palette, from the page and from inside the terminal. | ok |
| 9 | <kbd>⌘</kbd><kbd>=</kbd>, <kbd>⌘</kbd><kbd>-</kbd> and <kbd>⌘</kbd><kbd>0</kbd> changed nothing (the page's size and scale stayed the same), and nothing said why. The View menu has only **Toggle Full Screen**, and the window's zoom keys are off (`zoomHotkeysEnabled` is not set). Finding 2. | no |
| 10 | A link opened by the page (`window.open`, which is how terminal links open) went to `open https://example.org/…`, and the app stayed on its own page. A click on a link in the fake agent's reply did not reach the page behind the lock screen, and a click made by script is stopped by WebKit as a popup without a user gesture: the click itself is still to be tried. | ok (in part) |

## Menu, keys and window

| # | What happened | Result |
|---|---|---|
| 11 | Menu bar: **Agora** (About Agora, Services, Hide Agora ⌘H, Hide Others ⌥⌘H, Quit Agora ⌘Q), **File** (Close Window ⌘W, Close All ⌥⌘W), **Edit** (Undo ⌘Z, Redo ⇧⌘Z, Cut, Copy, Paste, Select All, AutoFill, Dictation, Emoji & Symbols), **View** (Toggle Full Screen ⌃⌘F), **Window** (Minimize ⌘M, Zoom, Close Window, Agora), **Help** (Open in Safe Mode). A binary started outside its bundle names the app menu after the program (`agora-desktop`); the bundle says **Agora**. | ok |
| 12 | Minimize and back, hide and back: each time the window came back at the same place and size, still connected. The Dock icon and <kbd>⌘</kbd><kbd>Tab</kbd> were not tried (they need an unlocked screen). | ok (in part) |
| 13 | Toggling full screen changed nothing while the app could not become active. Resizing to 900×600 did redraw the terminal at the new size: the shell's `tput cols; tput lines` said 106 and 28. Full screen itself is to be tried unlocked. | open |
| 14 | Resized to 900×600 and back. Quitting (the same `terminate:` as <kbd>⌘</kbd><kbd>Q</kbd>, sent as an Apple event) ended the app in 0.1 s. Started again, it opened on the same hub, signed in, without asking. The size was not kept, as expected. Finding 1 is the case where this fails. | ok |
| 15 | Help → **Open in Safe Mode** ended the app and macOS started it again with `--safe`. Started with `--safe`, the page's address has `?safe`. That it shows no plugins and the built-in theme is still to be seen on screen. | ok (in part) |

## Notifications

| # | What happened | Result |
|---|---|---|
| 16–18 | Not tried: the first notification asks for macOS's permission, which needs a person at an unlocked screen. | open |

## Findings

1. **A busy loopback port signs the person out at the next start.** The app keeps its loopback port in `hub.json` so that the page's
   origin, and with it the sign-in and the device key, stay the same across restarts. When that port is taken at start (seen here when
   a second copy of the app was started while the first still ran), the app falls back to a new port and saves the new one. That copy
   opens signed out, and so does every later start, until the person signs in again and trusts a new device key. Putting the old
   port back in `hub.json` brought the old sign-in back. Suggested fix: on fallback, use the new port for this run but keep the saved
   one. Not macOS-only (`apps/desktop/src-tauri/src/main.rs`, the tunnel's start).
2. **The zoom keys do nothing.**
   - <kbd>⌘</kbd><kbd>=</kbd>, <kbd>⌘</kbd><kbd>-</kbd> and <kbd>⌘</kbd><kbd>0</kbd> leave the page as it is, and nothing says why.
   - The View menu has no zoom items, and the window's zoom keys are off.
   - Suggested: turn on the window's zoom keys (Tauri `zoomHotkeysEnabled`, with its zoom permission), or add the usual View items.
   - Not macOS-only.
3. **<kbd>⌥</kbd><kbd>←</kbd> and <kbd>⌥</kbd><kbd>→</kbd> print `;3D` / `;3C` in a default zsh.**
   - xterm.js 6 sends `ESC [1;3D` for <kbd>⌥</kbd><kbd>←</kbd>. Version 5 turned it into `ESC b` on a Mac, which is what the Mac's
     own Terminal sends and what zsh and bash bind to "word back".
   - A default zsh has no binding for the longer form, so its tail lands in the line.
   - Suggested: on a Mac, when the program has not switched on the CSI u keyboard protocol, send `ESC b` / `ESC f` for
     <kbd>⌥</kbd><kbd>←</kbd> / <kbd>⌥</kbd><kbd>→</kbd>, next to the other keys in `apps/web/src/terminal/keys.ts`.
   - The browser window has the same behaviour, on every system's browser.

Notes, no change asked:

- The desktop app's device is listed as **Browser · macOS** when the node is asked to trust it. It is the app's WebKit, not a browser
  the person knows by that name.
- The home page's project filter says "1 machine(s)" (`filter-project-machines` in `locales/en/web.ftl`), without Fluent's plural.

## Screenshots

WebKit's own snapshots of the page.
- Light theme: [the terminal after rows 1 and 2](../screenshots/t395-desktop-terminal-light.png),
  [a Japanese word being composed (row 3)](../screenshots/t395-desktop-ime-light.png),
  [the command palette (row 8)](../screenshots/t395-desktop-palette-light.png).
- Dark theme: [the terminal, with the stray `3DX` of finding 3 above](../screenshots/t395-desktop-terminal-dark.png),
  [the command palette](../screenshots/t395-desktop-palette-dark.png).

## Still to do

After t-967's port and native zoom fixes land, check **View → Zoom In, Zoom Out, Actual Size** and
<kbd>⌘</kbd><kbd>=</kbd>, <kbd>⌘</kbd><kbd>-</kbd>, <kbd>⌘</kbd><kbd>0</kbd> in the app on the unlocked Mac. The code review and
Rust tests do not establish native shortcut delivery, menu activation or the terminal's redraw at the new size. Record the result
in both themes. Zoom should stay across Forget and reconnect and return to 100% after a restart. The shifted <kbd>⌘</kbd><kbd>+</kbd>
alias and focus-aware zoom keys on Windows/Linux are deferred; those systems use View without taking Control keys from terminals.

At an unlocked Mac:
- the confirming Enter of a real input method, and the candidate window's place (rows 3 and 7);
- momentum (row 4);
- copy and paste (row 5);
- a click on a link (row 10);
- the Dock icon and <kbd>⌘</kbd><kbd>Tab</kbd> (row 12);
- full screen (row 13);
- safe mode on screen (row 15);
- the notifications (rows 16–18).
