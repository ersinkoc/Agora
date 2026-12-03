# The desktop app on macOS, native checks, 2026-12-03 (roadmap M2.5, t-395)

An agent session (Claude Code) on the macOS machine went through the
[ten-minute checklist](2026-12-01-macos-desktop-checklist.md) on the desktop app built from `main` at `f74be9a6` (release
**0.3.52**), packed as `Agora.app` and signed ad hoc. It builds on mac/agent-59's automated t-830 run (build, Clippy and tests on
0.3.51), which could not drive the app's window.

How it was run, and where that differs from a person at a Mac:

- **A test bundle of its own.** The app's identifier was changed to a test one, so its saved hub, its WebKit storage and its
  notification permission were apart from any Agora the person uses. Its hub and node ran in a scratch home on `127.0.0.1`, with one
  Shell agent and one fake structured agent (`agora-fake-agent --acp`): no real agent, account or token.
- **Driven from inside.** A small driver, compiled into this test build only and never committed, read commands on standard input and
  ran them on the app's main thread: AppKit events for the mouse and keys, the menus' own items, the window's own calls, and script in
  the page for reading what it shows. Links were caught by a stand-in `open` on the app's `PATH` that only writes the address down.
- **The screen was locked for the whole run.** A locked Mac lets no app become active, so the window never had key focus: keys, the
  input methods, the clipboard, clicks in the page and full screen could not be tried, and macOS gives no screenshots. Those rows are
  marked **open** below. They wait for the maintainer to unlock the Mac, for a second run (the driver again, or the maintainer with
  the checklist).

**Result so far:** the menus, minimize and hide, resizing, quitting and reopening on the same hub, Help → Open in Safe Mode and the
hand-off of links to the default browser work. Two things are worth fixing, neither of them macOS-only: a busy loopback port
moves the app to a new one for good and so signs the person out, and the zoom keys do nothing. Both were sent to agent-113 for a
board task (the first is to be fixed on blackview), and the two wording notes go to the window-polish batch.

## Terminal

| # | What happened | Result |
|---|---|---|
| 1–3 | Not tried: keys and input methods need the window to have focus. | open |
| 4 | `seq 1 400` ran in the Shell agent, but a window behind the lock screen is not drawn (WebKit holds the page's animation frames), so the terminal had nothing on screen to scroll. | open |
| 5–6 | Not tried: the clipboard and keys need focus. | open |

## Chat and page

| # | What happened | Result |
|---|---|---|
| 7–8 | Not tried: keys need focus. | open |
| 9 | Not tried by key. From the code: the View menu has only **Toggle Full Screen**, and the window's zoom keys are off (`zoomHotkeysEnabled` is not set), so <kbd>⌘</kbd><kbd>+</kbd>, <kbd>⌘</kbd><kbd>-</kbd> and <kbd>⌘</kbd><kbd>0</kbd> should do nothing and say nothing. Finding 2. | open |
| 10 | A link opened by the page (`window.open`, which is how terminal links open) went to `open https://example.org/…`, and the app stayed on its own page. A click on a link in the fake agent's reply did not reach the page behind the lock screen, and a click made by script is stopped by WebKit as a popup without a user gesture: the click itself is still to be tried. | ok (in part) |

## Menu, keys and window

| # | What happened | Result |
|---|---|---|
| 11 | Menu bar: **Agora** (About Agora, Services, Hide Agora ⌘H, Hide Others ⌥⌘H, Quit Agora ⌘Q), **File** (Close Window ⌘W, Close All ⌥⌘W), **Edit** (Undo ⌘Z, Redo ⇧⌘Z, Cut, Copy, Paste, Select All, AutoFill, Dictation, Emoji & Symbols), **View** (Toggle Full Screen ⌃⌘F), **Window** (Minimize ⌘M, Zoom, Close Window, Agora), **Help** (Open in Safe Mode). A binary started outside its bundle names the app menu after the program (`agora-desktop`); the bundle says **Agora**. | ok |
| 12 | Minimize and back, hide and back: each time the window came back at the same place and size, still connected. The Dock icon and <kbd>⌘</kbd><kbd>Tab</kbd> were not tried (they need an unlocked screen). | ok (in part) |
| 13 | Toggling full screen changed nothing while the app could not become active. To be tried unlocked. | open |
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
2. **The zoom keys do nothing.** There is no zoom item in the View menu and the window's zoom keys are off, so the page cannot be made
   larger or smaller and nothing says why. Suggested: turn on the window's zoom keys (Tauri `zoomHotkeysEnabled`, with its zoom
   permission), or add the usual View items. To be confirmed by hand. Not macOS-only.

Notes, no change asked:

- The desktop app's device is listed as **Browser · macOS** when the node is asked to trust it. It is the app's WebKit, not a browser
  the person knows by that name.
- The home page's project filter says "1 machine(s)" (`filter-project-machines` in `locales/en/web.ftl`), without Fluent's plural.

## Still to do

Rows 1–9, 12 (Dock, <kbd>⌘</kbd><kbd>Tab</kbd>), 13, 15 (on screen) and 16–18, with screenshots in both themes, at an unlocked Mac.
