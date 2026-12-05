# The desktop app on macOS, native checks, 2026-12-03 and 04 (roadmap M2.5, t-395)

An agent session (Claude Code) on the macOS machine went through the
[ten-minute checklist](2026-12-01-macos-desktop-checklist.md) on the desktop app built from `main` at `f74be9a6` (release
**0.3.52**; the second and third runs, on 2026-12-04, with the shell built from `6c8d8bfec`, whose desktop code is the same and
has neither t-967 nor the fix for finding 3), packed as `Agora.app` and signed ad hoc. It builds on mac/agent-59's automated t-830 run (build, Clippy and tests on
0.3.51), which could not drive the app's window. A fourth run, on 2026-12-04 at about 03:15, rechecked the fixes: the hub and its
page built from `534d3c46e`, and the shell from the code of `534d3c46e` (t-967 and the fixes for findings 4 and 5).

How it was run, and where that differs from a person at a Mac:

- **A test bundle of its own.** The app's identifier was changed to a test one, so its saved hub, its WebKit storage and its
  notification permission were apart from any Agora the person uses. Its hub and node ran in a scratch home on `127.0.0.1`, with one
  Shell agent and one fake structured agent (`agora-fake-agent --acp`): no real agent, account or token.
- **Driven from inside.** A small driver, compiled into this test build only and never committed, read commands on standard input and
  ran them on the app's main thread: AppKit events for the mouse and keys, the menus' own items, the window's own calls, and script in
  the page for reading what it shows. Links were caught by a stand-in `open` on the app's `PATH` that only writes the address down.
- **The screen was locked for the first two runs.** A locked Mac lets no app become active, so the window never had key focus.
  Even so:
  - A field the page focuses by itself takes keys and the input method's text. The driver sends them to the window and to its
    first responder, as AppKit does.
  - The page counts as hidden and draws nothing. The driver turns WebKit's window-occlusion check off.
  - Screenshots come from WebKit's own snapshot of the page.
  - What a locked Mac does not allow: clicks and drags in the page, the clipboard, the Edit menu acting on the page, full screen,
    WebKit's trackpad momentum, and notification permission.
  - The third run, on 2026-12-04 at about 02:00, came after the Mac was unlocked.
    - The person at the Mac answered macOS's notification and keychain prompts.
    - The test app's identifier was back to its compiled one, so its notifications came from the app itself.
    - Those rows were tried then.
- **A real input method was not used.** The dead key, the emoji picker and the Japanese input method were played as the calls they
  make (`setMarkedText`, then `insertText`). The Enter that a real input method takes to confirm a word cannot be played that way.

**Result.**
- **Works:**
  - typing: Turkish letters, a dead key, an emoji, a Japanese word;
  - scrolling the history, <kbd>⌃</kbd><kbd>C</kbd>, copy and paste, <kbd>⌘</kbd><kbd>K</kbd>;
  - the menus, minimize, hide and reopen, resizing and full screen (the terminal follows);
  - quitting and reopening on the same hub, Help → Open in Safe Mode;
  - a notification when an agent finishes, and one for the approvals waiting.
- **Worth fixing:**
  - A busy loopback port moves the app to a new one for good, and so signs the person out (finding 1).
  - The zoom keys do nothing (finding 2).
  - <kbd>⌥</kbd><kbd>←</kbd> prints stray characters in a default zsh (finding 3).
  - A click on a link in an agent's reply opens nothing (finding 4).
  - After full screen, keys go nowhere until a click (finding 5).
  - A click on a notification does nothing (finding 6).
- All went to agent-113 for the board. The two wording notes go to the window-polish batch.
- **Fixed, and seen fixed in the app in the fourth run:**
  - findings 1 and 2 by t-967 (`38e21f2b9`);
  - finding 3 by `9720525dc`;
  - findings 4 and 5 by `534d3c46e`.
- Finding 6 is investigated, not fixed: see [follow-ups](../backlog/follow-ups.md).

## Terminal

| # | What happened | Result |
|---|---|---|
| 1 | `echo şğüıİöç ÇĞÜ` showed every letter as typed and was echoed back the same. The shell got exactly the UTF-8 bytes typed. | ok |
| 2 | The dead key (`´` marked, then `é`) and an emoji, as the input method sends them: `é` once, the emoji once, the cursor after it. The shell got `é😀` and nothing else. | ok |
| 3 | `にほん` marked shows inline at the cursor, underlined as a composition. Choosing `日本` puts it in once and does not run the line. Not tried: the candidate window's place and the confirming Enter (a real input method). | ok (in part) |
| 4 | After `seq 1 400`, a two-finger swipe (began, changed, ended) scrolled up through the history, and a typed key brought the view back to the bottom. Momentum could not be seen: WebKit makes its own momentum from the display's frames, and the page got no wheel events from it behind the lock. | ok (in part) |
| 5 | A drag over a line of output and <kbd>⌘</kbd><kbd>C</kbd> put exactly that text on the clipboard. Two lines on the clipboard, pasted with <kbd>⌘</kbd><kbd>V</kbd>, waited in the line as one paste: nothing ran until Enter, which then ran both. Behind the lock screen neither a drag nor the clipboard had reached the page. | ok |
| 6 | <kbd>⌃</kbd><kbd>C</kbd> stopped `sleep 30` at once. <kbd>⌥</kbd><kbd>←</kbd> did not move by word in zsh: it printed `;3D` into the line. Finding 3. Fourth run: in `cat -v`, <kbd>⌥</kbd><kbd>←</kbd> twice and <kbd>⌥</kbd><kbd>→</kbd> once gave `^[b^[b^[f`, the word keys zsh binds. | ok (fixed) |

## Chat and page

| # | What happened | Result |
|---|---|---|
| 7 | In the composer, a word from the input method (`日本語`) did not send; a second Enter sent it. The composer also holds an Enter that comes within 80 ms of the word ending (as WebKit orders it), so it does not send. The real input method's Enter is still to be tried. | ok (in part) |
| 8 | <kbd>⌘</kbd><kbd>K</kbd> opened the command palette, from the page and from inside the terminal. | ok |
| 9 | <kbd>⌘</kbd><kbd>=</kbd>, <kbd>⌘</kbd><kbd>-</kbd> and <kbd>⌘</kbd><kbd>0</kbd> changed nothing (the page's size and scale stayed the same), and nothing said why. The View menu has only **Toggle Full Screen**, and the window's zoom keys are off (`zoomHotkeysEnabled` is not set). Finding 2. Fourth run: View has **Zoom In ⌘=**, **Zoom Out ⌘-** and **Actual Size ⌘0**. The keys, sent as AppKit routes them and with the terminal focused, and the menu items, changed the page in steps of 10% (1200, then 1090 and 999 CSS pixels wide; 1333 at 90%), and Actual Size went back to 100%. The terminal took the new size (62×31 at 100%, 113×10 at 120%, where the page takes its narrow layout). The zoom stayed across Forget and reconnect, and a restart opened at 100%. | ok (fixed) |
| 10 | A link opened by the page with `window.open`, which is how terminal links open, went to `open https://example.org/…`; the app stayed on its own page. A real click on a link in the fake agent's reply reached the link, and nothing opened. Finding 4. With the fix, the same click went to `open https://example.org/t395-link` and the window stayed on the hub's page. | ok (fixed) |

## Menu, keys and window

| # | What happened | Result |
|---|---|---|
| 11 | Menu bar: **Agora** (About Agora, Services, Hide Agora ⌘H, Hide Others ⌥⌘H, Quit Agora ⌘Q), **File** (Close Window ⌘W, Close All ⌥⌘W), **Edit** (Undo ⌘Z, Redo ⇧⌘Z, Cut, Copy, Paste, Select All, AutoFill, Dictation, Emoji & Symbols), **View** (Toggle Full Screen ⌃⌘F), **Window** (Minimize ⌘M, Zoom, Close Window, Agora), **Help** (Open in Safe Mode). A binary started outside its bundle names the app menu after the program (`agora-desktop`); the bundle says **Agora**. Eighth run: the menus are now the app's own (80742abb1, f033c374c, c2fc51f07), see row 21. | ok |
| 12 | <kbd>⌘</kbd><kbd>M</kbd>, then the app's reopen event, which is the one a Dock click sends: the window came back. <kbd>⌘</kbd><kbd>H</kbd>, then making the app active as <kbd>⌘</kbd><kbd>Tab</kbd> does: back as well. Each time it came back at the same place and size, still connected. Eighth run: closing the window now hides it as well, row 22. | ok |
| 13 | <kbd>⌃</kbd><kbd>⌘</kbd><kbd>F</kbd> went to full screen and back. The terminal redrew at each size: in full screen the shell's `tput cols; tput lines` said 207 and 60, and after resizing to 900×600 they said 106 and 28. Back from full screen, though, typing went nowhere until a click in the page. Finding 5. With the fix, six turns in and out of full screen (<kbd>⌃</kbd><kbd>⌘</kbd><kbd>F</kbd> and the window's own toggle) each left the keys working in the terminal, and the composer kept its focus too. | ok (fixed) |
| 14 | Resized to 900×600 and back. Quitting (the same `terminate:` as <kbd>⌘</kbd><kbd>Q</kbd>, sent as an Apple event) ended the app in 0.1 s. Started again, it opened on the same hub, signed in, without asking. The size was not kept, as expected. Finding 1 is the case where this fails. Fourth run, with its saved port held by another program: the app opened on a new port for that run (signed out there, as a new origin is) and kept the saved port in `hub.json`. With the port free again, the next start was back on it, signed in. | ok |
| 15 | Help → **Open in Safe Mode** ended the app and macOS started it again with `--safe`. Started with `--safe`, the page's address has `?safe`, and the page says "Safe mode: no plugins, the built-in theme." with **Leave safe mode**. At 1200×800 that notice covers the composer's hint and its send button. | ok |

## Notifications

| # | What happened | Result |
|---|---|---|
| 16 | With **App notifications** on and the app hidden (<kbd>⌘</kbd><kbd>H</kbd>), a turn's end brought one notification from Agora naming the agent (seen by the person at the Mac). | ok |
| 17 | A click on that notification left the app hidden, on the page it was on. The window did not come forward, and the agent did not open. Seen twice. Finding 6. | no |
| 18 | With the app hidden, an agent's approval request brought one notification giving the number of approvals waiting (1). The window's title said `(1) Agora`. | ok |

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

4. **A click on a link in an agent's reply opens nothing.**
   - Where: on macOS, any `target="_blank"` link the page shows, such as links in chat replies.
   - Cause: wry asks the window's navigation rule about every navigation, a new window's included
     (`navigation_policy` in wry 0.57).
     - The shell's `on_navigation` answers no for an outside address.
     - So WebKit cancels the click before it asks for a new window, and `on_new_window`, which would hand the address to the
       browser, never runs.
   - `window.open` does reach `on_new_window`, so terminal links work.
   - Suggested: tell a new window's navigation from the window's own, or have the shell turn such a click into `window.open`.
   - Linux's WebKit may well do the same. The follow-up "Run the desktop app's links on each system" covers checking it there.
5. **After full screen, keys go nowhere until a click.**
   - Seen after <kbd>⌃</kbd><kbd>⌘</kbd><kbd>F</kbd> twice: the window is the key window again, but its first responder is no longer
     the web view.
   - So the page has no focus (`document.hasFocus()` is false) and gets no `keydown`.
   - One click in the page brings typing back.
   - Suggested: give the web view the focus again when full screen ends.
   - macOS only.
6. **A click on a notification does nothing.**
   - The shell's `clicked` should bring the window forward and open the agent; it never ran.
     - The app stayed hidden, and the page's address did not change.
     - This was with the bundle's identifier equal to the identifier the notifications are sent under.
   - So on macOS the notification plugin's wait for the click does not reach the app.
   - macOS only.
   - Cause, proven without a click (2026-12-04): notify-rust 4.18.2's `wait_for_response` never waited for a notification without
     buttons. mac-notification-sys sends one fire-and-forget unless it asks for a click, so the wait ended about 0.1 s after the
     notification came, reported as expired, and any later click reached nobody. A probe doing what the plugin does (its own thread,
     the main run loop running) showed this with 4.18.2; with notify-rust 4.19.0, which asks for the click, it was still waiting
     90 s later, well after the banner left the screen.
   - Fixed by moving the desktop app to notify-rust 4.19.0. The click, on the banner and in Notification Center, was seen working by
     the maintainer on 2026-12-05 (eleventh run).
   - The cost of the longer wait, measured with the probe (the plugin's way: a thread per notification, each polling the delivered
     list on the main run loop every 0.5 s), idle, on this Mac:

     | Notifications left listed | Threads | CPU at idle | Worst main-thread latency |
     |---|---|---|---|
     | 1 | 5 | 0.10 % | 0.05 ms |
     | 10 | 14 | 2.7 % | 6.5 ms |
     | 50 | 54 | 18.9 % | 46 ms |
     | 50, the shell's cap | 4 | 0.12 % | 0.04 ms |

     - Removing the listed notifications (what Clear in Notification Center does to the list the library polls) ended every wait within
       0.1–0.7 s; quitting the app ends them with its process.
     - So the shell now removes its earlier listed notifications before it shows the next one (`agora_platform::clear_app_notifications`,
       on the main thread): only the newest is listed and waits, and it stands for what waited.
7. **The Mac's line keys do not reach the start or end of a line in a default zsh.** (Sixth run, row 20.)
   - <kbd>fn</kbd><kbd>←</kbd> and <kbd>fn</kbd><kbd>→</kbd> (Home and End) send xterm's `ESC [ H` and `ESC [ F`. macOS's
     `/etc/zshrc` binds Home and End to terminfo's `khome` and `kend`, which for `xterm-256color` are `ESC O H` and `ESC O F`, the
     forms of keypad mode; it never switches that mode on. So in a default zsh both keys do nothing, and the text typed after End
     lands where the cursor was.
   - <kbd>⌘</kbd><kbd>←</kbd> and <kbd>⌘</kbd><kbd>→</kbd> send nothing, and <kbd>⌘</kbd><kbd>⌫</kbd> sends `DEL`, deleting
     one character. In a Mac text field these go to the line's start and end and delete to its start.
   - The terminal stays usable: <kbd>⌃</kbd><kbd>A</kbd> and <kbd>⌃</kbd><kbd>E</kbd> work, and <kbd>⌥</kbd><kbd>←</kbd>,
     <kbd>⌥</kbd><kbd>→</kbd> and <kbd>⌥</kbd><kbd>⌫</kbd> move and delete by word.
   - Decided by agent-113 (2026-12-04): on a Mac, while the terminal has the focus and the program has no enhanced keyboard protocol on,
     <kbd>⌘</kbd><kbd>←</kbd> sends `^A`, <kbd>⌘</kbd><kbd>→</kbd> `^E` and <kbd>⌘</kbd><kbd>⌫</kbd> `^U`, as Mac terminals do
     (`macLineKey` in `apps/web/src/terminal/keys.ts`). Elsewhere in the page the keys stay the browser's (Back and Forward), and Windows
     and Linux are not changed. Home and End stay as xterm sends them.

8. **A trackpad swipe barely reaches a program that has the mouse on.** (Ninth run, row 25.)
   - With mouse reporting on (tmux with its mouse on, vim with `mouse=a`, htop), a slow swipe sent no wheel report and a fast one 4,
     where the swipe covered 17 rows. Chrome and WebKit in a browser gave the same counts, so it is the page, not the app.
   - xterm.js sends at most one report for each wheel event, and only for a third of a pixel event's rows. The terminal passed each
     trackpad event on to it as it came.
   - Fixed (approved by agent-113, 2026-12-04): with the mouse on, the terminal counts a trackpad's pixels into rows itself
     (`wheel.ts`). For each whole row it hands xterm.js one event of one line, never more than the terminal has rows. A wheel's notch
     is passed on as before.

Notes, no change asked:

- The desktop app's device is listed as **Browser · macOS** when the node is asked to trust it. It is the app's WebKit, not a browser
  the person knows by that name. Fixed in `07187e9d4`: it is listed as "Desktop app".
- The home page's project filter says "1 machine(s)" (`filter-project-machines` in `locales/en/web.ftl`), without Fluent's plural.
  Fixed in `07187e9d4`.
- Safe mode's notice covers the composer's hint and send button at 1200×800 (row 15). Fixed: the notice is now part of the main
  window's status line, and at the top of the phone window, so it covers nothing.
- At 120% the page is 999 CSS pixels wide and takes its narrow layout. There, an open **Needs you** panel lies over the right part of the
  agent list and the terminal, which keep their full width under it (the terminal stays 113 columns wide); closing the panel shows
  them. The same holds in a browser window that narrow.
- The shell's Forget is granted to its connect screen, but no screen offers it; the fourth run called it from that screen's script.

## Links, the plugin frame and the preview (2026-12-04, fifth run)

The macOS part of the follow-up "Run the desktop app's links on each system", in the fourth run's app (shell from `534d3c46e`, hub
0.3.52), behind a locked screen. A real click reaches no page while the screen is locked, so each link was clicked by the page's own
`click()`, which takes the same path through the shell's link script (`NEW_WINDOW_LINKS`).

- A conversation's `https` link, clicked twice: two `open https://example.org/t395-link` in the stand-in opener's log, and the window
  stayed on the hub's page. Row 10 had the first click as a real one.
- A terminal link (`window.open`), twice: two `open` lines, the window stayed.
- The plugin frame: the sample plugin, loaded for development with its grants, drew its frame (`/plugin-frame.html`, `sandbox=allow-scripts`)
  in the pane with the agent list from the hub.
- The preview: a port opened from the Preview pane (a scratch `http.server` on loopback) is refused by the hub with `no_origin`, as
  its spec says for a window that reaches the hub through a tunnel; the app always does. The pane says so, nothing went to the opener
  and the window stayed. Its **Open in a new tab** opens nothing either (the shell drops the blank window it asks for). Under the refusal
  the pane still said "Opening the preview…"; fixed, it now says only why. The app showing no preview at all is a follow-up.

## Line keys in the terminal (2026-12-04, sixth run)

The same app and hub as the fifth run, behind a locked screen. Each key was sent as AppKit routes it (through the menu's key
equivalents first, then to the window) into the shell agent's terminal. Row 19 reads the bytes in raw mode, as `cat -v` would show
them; row 20 reads what they do to a line in the default zsh (`/etc/zshrc`, `TERM=xterm-256color`).

| # | What happened | Result |
|---|---|---|
| 19 | <kbd>←</kbd> `ESC [ D`. <kbd>⌥</kbd><kbd>←</kbd> `ESC b`. <kbd>⌥</kbd><kbd>⌫</kbd> `ESC DEL`. <kbd>⌫</kbd> `DEL`. <kbd>fn</kbd><kbd>←</kbd> (Home) `ESC [ H`, <kbd>fn</kbd><kbd>→</kbd> (End) `ESC [ F`, <kbd>fn</kbd><kbd>⌫</kbd> (forward delete) `ESC [ 3 ~`: xterm's forms. <kbd>⌘</kbd><kbd>←</kbd> and <kbd>⌘</kbd><kbd>→</kbd> sent nothing, <kbd>⌘</kbd><kbd>⌫</kbd> sent `DEL`. None of them changed the page's address. | ok |
| 20 | In zsh: <kbd>⌥</kbd><kbd>⌫</kbd> deleted the word before the cursor, and <kbd>fn</kbd><kbd>⌫</kbd> the character under it. <kbd>fn</kbd><kbd>←</kbd> and <kbd>fn</kbd><kbd>→</kbd> left the cursor where it was, <kbd>⌘</kbd><kbd>←</kbd> and <kbd>⌘</kbd><kbd>→</kbd> did nothing, and <kbd>⌘</kbd><kbd>⌫</kbd> deleted one character. Finding 7. With the fix (the page built from it, served by the same hub): <kbd>⌘</kbd><kbd>←</kbd> sent `^A`, <kbd>⌘</kbd><kbd>→</kbd> `^E` and <kbd>⌘</kbd><kbd>⌫</kbd> `^U`; in zsh `cho ab`, <kbd>⌘</kbd><kbd>←</kbd>, `e`, <kbd>⌘</kbd><kbd>→</kbd>, `c` ran `echo abc`, and <kbd>⌘</kbd><kbd>⌫</kbd> cleared the line. <kbd>⌥</kbd><kbd>←</kbd> still sent `ESC b` and <kbd>⌃</kbd><kbd>←</kbd> `ESC [ 1 ; 5 D`. With the focus outside the terminal, <kbd>⌘</kbd><kbd>←</kbd> was not taken: WebKit went back a page, as before. Home and End are left as they are. | ok (fixed in part) |

<kbd>⌘</kbd><kbd>W</kbd> could not be tried: behind the lock the app never becomes active and has no key window, so neither the key
nor **File → Close Window** reached the window. The shell does not handle a window's close, so by the code the app ends with its
window rather than staying in the Dock; that is for the person to see. Eighth run: the shell now hides the window on close (row 22).

## Performance gates (2026-12-04, seventh run)

The app's start and idle use were measured in a release build from `aa40f2361`: [performance.md, "The desktop app on macOS"](../design/performance.md#the-desktop-app-on-macos-m25-performance-gates-2026-12-04).
- The first useful paint came 420 ms after launch with the web cache (worst 445 ms), and 443 ms without it (worst 448 ms). The budget
  is 500 ms and 1.5 s: ok.
- Idle, the app and its WebKit processes used 0.55% of a core with one pane and 0.50% with six (worst 0.73%). They held 413 MB and
  475 MB resident, added up.
- Seen in the six-pane screenshot: in a pane about 355 px wide and 345 px tall, a chat's message box is taller than the room left to it.
  It reaches over the bar of the pane below, and the line above it ("Nothing said yet") is cut under the state chip. Sent to agent-113.

## Menu bar, closing and the window's place (2026-12-04, eighth run)

Driver builds with a fresh bundle id each (`perf3` to `perf7`), on the scratch hub, behind the locked screen. The Turkish runs set the
app's own language only (`-AppleLanguages (tr)`, `LANG=en` as a Dock start has none), no system setting.

| # | What happened | Result |
|---|---|---|
| 21 | Menu bar (80742abb1, f033c374c, c2fc51f07): **Agora** (About Agora; Settings… ⌘,; Services; Hide Agora ⌘H; Hide Others ⌥⌘H; Show All; Quit Agora ⌘Q), **File** (Close Window ⌘W once, Close All ⌥⌘W), **Edit**, **View** (Zoom In ⌘=, Zoom Out ⌘-, Actual Size ⌘0, Toggle Full Screen), **Window** (Minimize ⌘M, Zoom, Bring All to Front, Agora), **Help** (Open in Safe Mode ⌥⇧⌘S). Show All and Bring All to Front acted. Settings… and ⌘, opened the hub page's Settings, also from a minimized window. In Turkish the whole bar was Turkish, the items macOS adds itself (Otomatik Doldur, Dikte'yi Başlat…, Emoji ve Semboller, Tümünü Kapat) and the full-screen item's ⌃⌘F alternate included; Ayarlar… and Yakınlaştır acted there too. | ok |
| 22 | Closing the window (`performClose:`, what ⌘W and the close button send; 466ebaaa6) hid it and the app ran on. The reopen event a Dock click sends (`open -b`) showed it again, also from minimized; closed in full screen, macOS left full screen and hid it. Hidden, with App notifications on, a fake agent's finished turn brought the shell's notice ("… finished."). Quit (`terminate:`, as ⌘Q) ended the app in 0.3 s with status 0. The keys themselves need a key window, which a locked Mac never gives (roadmap M2.5). | ok (in part) |
| 23 | The window's size and place (3930c38df): moved and resized to 900 × 600, then quit, it opened there again; after a move and `kill -9`, the last place came back (saved 0.5 s after the move). A saved place on no display, and a file cut short, opened it centred at 1200 × 800. A size larger than the display opened at the display's work area. Maximized, quit and started again, it opened maximized, and unmaximized went back to its earlier size. Closed and quit at once, it opened where it was closed. | ok |

## Trackpad swipes in the terminal (2026-12-04, ninth run)

The driver build `perf8` on the scratch hub, behind the locked screen. Each swipe was posted as a Mac trackpad sends it: a began
phase, small pixel steps 16 ms apart, then ended. The steps were slow (24 px in all), medium (66 px) and fast (273 px), at rows 16 px
high. A script read the bytes the program got, in a fake agent's terminal.

| # | What happened | Result |
|---|---|---|
| 24 | On the alternate screen without the mouse (a pager), each swipe gave one arrow key per row it covered: 1, 4 and 17, up or down as swiped. | ok |
| 25 | With mouse reporting on (1000 and SGR 1006), the same swipes gave 0, 0 and 4 wheel reports: finding 8. With the fix (the page built from it, served by the same hub), they gave 1, 4 and 17 at the pointer's cell, each the right way. `scripts/e2e-terminal-wheel.mjs` checks the same swipes in Chrome and WebKit: red before the fix, green after. | ok (fixed) |
| 26 | Over the main screen's history the same swipes moved the view 2, 5 and 21 lines, about 1.2 times the rows they cover. xterm.js's own scroll bar does this. It was left as it is. | ok |

## A file dropped on the window (2026-12-04, tenth run)

Built after the maintainer chose option (a) of [the design note](../design/file-drop.md): the path of a file dropped on a terminal or a
chat of an agent on this machine is pasted, quoted, with no Enter; elsewhere the pane says why. Checked without a real drop:
`scripts/e2e-desktop-drop.mjs` makes the shell's call in Chrome and WebKit, and a probe on the node's PTY read the bytes. The shell's
part (the native drop, this machine's node id, the point) is tested in `apps/desktop/src-tauri/src/drop.rs`.

| # | What happened | Result |
|---|---|---|
| 27 | A real drop from Finder needs an unlocked screen: one file and two files with spaces and a `'` in their names, on a terminal of this machine's agent, at 100% and 120% zoom and on a second display; on a chat; on a pane of another machine. Expected: the quoted paths at the cursor with no Enter (a terminal, a chat's message box), and the note on the other machine's pane ([screenshots](../screenshots/desktop-drop-note-light.png), [dark](../screenshots/desktop-drop-note-dark.png)). | needs a person at an unlocked Mac |

## Links, the plugin frame and opening Agora in the browser (2026-12-05, twelfth run)

t-2886's macOS half: the [links checklist](2026-12-04-desktop-links-checklist.md) again, in the app built at main (`29d350604`, 0.3.56
sources, with ADR-0048 Amendment B's **Open Agora in the browser**), behind a locked screen. The app had a test identifier
(`dev.agora.desktop.t2886`) and the in-app driver of the earlier runs. A scratch hub and node from the same commit ran on `127.0.0.1`,
with one Shell agent and one fake structured agent (`agora-fake-agent --acp`); no real agent, account or token. A stand-in `open`
first in the app's `PATH` logged each address handed to the system's opener. Every click was the page's own (`click()`, or mouse
events dispatched on the terminal's screen), since a real click reaches no page behind the lock.

| # | What happened | Result |
|---|---|---|
| L1, L2 | A link in the fake agent's conversation (`https://example.org/t2886-chat`), clicked twice: two `open` lines with that address; the window stayed on the hub's page. | ok |
| L3, L4 | `echo https://example.org/t2886-term` in the Shell agent, then a <kbd>⌘</kbd>+click on the link (mouse move, then press and release with ⌘ on the terminal's screen), twice: two `open` lines; the window stayed. The same click without ⌘ opened nothing. | ok |
| L5 | Settings → Agents, a card's repository link: one `open` with the project's page. | ok |
| L6 | `location` set to `https://example.org/`, `file:///etc/hosts`, the hub under `localhost:<tunnel port>` and the hub's own port: the window stayed on the hub's page each time, and nothing opened. | ok |
| L7 | `window.open` with `javascript:alert(1)`, with a `javascript:` address that would mark its opener, and with `file:///etc/hosts`: each returned `null`, the opener was not marked, and nothing opened. | ok |
| P1 | The sample plugin, packed with `scripts/pack-plugin.mjs` and loaded for development with its grants: its frame (`/plugin-frame.html`, `sandbox=allow-scripts`) listed both agents from the hub. | ok |
| P2 | A reload with the plugin's pane open: the frame loaded again with both rows, and the window stayed. | ok |
| B1 | The Preview pane says previews open in the browser and offers **Open Agora in the browser** ([light](../screenshots/t2886-desktop-preview-light.png), [dark](../screenshots/t2886-desktop-preview-dark.png)). One press: one `open https://127.0.0.1:<hub port>/`, the hub's own address from the app's saved hub; the window stayed. | ok |
| B2 | A second press 0.5 s later: no second `open` (the shell's 2 s gap), but the pane then said "The app could not open your browser", under a browser that had just opened. A press 3 s later opened it again and cleared the words. | no, fixed |

B2's cause: the shell answers `busy` inside its 2 s gap, and the page counted every answer but none as a failure. Fixed in the page
(`apps/web/src/net/desktopBrowser.ts`): `busy` counts as opened, and seen in the app with the fix (two quick presses, one `open`, no
words). Not run here: the command from safe mode, and from an app with no saved hub (`refused`).

## Screenshots

WebKit's own snapshots of the page.
- Light theme: [the terminal after rows 1 and 2](../screenshots/t395-desktop-terminal-light.png),
  [a Japanese word being composed (row 3)](../screenshots/t395-desktop-ime-light.png),
  [the command palette (row 8)](../screenshots/t395-desktop-palette-light.png),
  [the terminal in full screen (row 13)](../screenshots/t395-desktop-fullscreen-light.png),
  [safe mode (row 15)](../screenshots/t395-desktop-safe-mode-light.png),
  [zoom at 120%, with finding 3's fix in `cat -v` (rows 6 and 9)](../screenshots/t395-desktop-zoom-light.png).
- Dark theme: [the terminal, with the stray `3DX` of finding 3 above](../screenshots/t395-desktop-terminal-dark.png),
  [the command palette](../screenshots/t395-desktop-palette-dark.png),
  [zoom at 120% (row 9)](../screenshots/t395-desktop-zoom-dark.png).

## Still to do

t-967's zoom and saved port, and the fixes for findings 3 to 5, were seen in the app in the fourth run (rows 6, 9, 10, 13 and 14).
The shifted <kbd>⌘</kbd><kbd>+</kbd> alias and focus-aware zoom keys on Windows/Linux are deferred; those systems use View without
taking Control keys from terminals.

Done by the maintainer at the unlocked Mac on 2026-12-05 (eleventh run), reported through agent-191: <kbd>⌘</kbd><kbd>W</kbd> and
**File → Close Window** (then the Dock), the notifications (finding 6's click on the banner and in Notification Center included), the
confirming Enter of a real input method (rows 3 and 7), Help → **Open in Safe Mode**, and <kbd>⌘</kbd><kbd>Q</kbd>. No failures were
reported. This session saw none of it on screen or in a log: the build of main it started for the run (0.3.55 sources, ad hoc signed)
was still running when the report came, so the checks were most likely made in the maintainer's own Agora app (0.3.56).

Still open, for a person at the Mac:
- the candidate window's place for a real input method (rows 3 and 7);
- a file dropped from Finder on a terminal, a chat and another machine's pane (row 27);
- momentum on a real trackpad (rows 4 and 24 to 26 had no momentum).
