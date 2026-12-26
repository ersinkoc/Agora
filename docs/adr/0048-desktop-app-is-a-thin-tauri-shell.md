# 0048. The desktop app is a thin Tauri shell around the hub's page
Status: Accepted
Date: 2026-11-10
Amended: 2026-11-26 (Amendment A below, accepted by the maintainer 2026-11-26: the hub's page may ask the app for a notification).
Amended: 2026-12-05 (Amendment B below, accepted by the maintainer 2026-12-05: the hub's page may ask the app to open the hub in the
person's browser, where previews open).
Amended: 2026-12-07 (Amendment D below, accepted by the maintainer 2026-12-07: on macOS the title bar is drawn over the page, and the
hub's page may start a drag of its own window).

## Context
ADR-0005 chose a web-first client with a Tauri desktop package; `apps/desktop` holds only a README. The web client already does
sign-in, device-key approvals (ADR-0028), notifications and every screen. A desktop app should add what a browser tab lacks
(its own window and icon, a menu-bar presence, native notifications when no tab is open, a place to keep the hub address) without
becoming a second client to build, test and translate. The hub uses a private certificate authority (ADR-0015), which an ordinary
webview does not trust.

## Decision
1. **The shell loads the hub's page; it does not bundle a copy.** The app asks for a hub address once, stores it, and opens
   `https://<hub>/` in its webview, so the client and the hub always match and the shell never needs updating for a client change.
2. **No native bridge for the remote page.** The page gets no Tauri commands, no file-system or shell access. The shell has
   its own small, local screens only: choose a hub, show a connection error, show the hub's certificate fingerprint on first use.
3. **Certificate trust is pinned, not widened:** the shell trusts the hub's CA fingerprint the user confirms on first use (the same
   fingerprint `agora hub code` prints) for that hub only, never the system store.
4. **Device keys stay where ADR-0028 puts them:** a non-extractable WebCrypto key in the webview's own storage. Moving keys into the
   operating system keychain is a separate decision (it changes the trust story) and is not part of this ADR.
5. **Native notifications:** the shell may show an OS notification for a waiting approval while its window is hidden, using the
   same event the page already receives; it carries no approval content beyond the page's own text, and clicking opens the page at the approval (ADR-0046 link form).
6. **Releases:** built in CI for the three desktop platforms, signed per platform where possible, updated through the project's
   signed-release scheme (ADR-0019) and never by a self-updater that trusts a different key.
7. **New third-party code is a stated cost:** Tauri and its webview crates enter only in `apps/desktop`, never in a crate the node
   or hub links; `cargo deny` covers them in CI.

## Implementation note
A webview trusts the system's certificate store and offers no way to pin one CA, so decision 3 is carried out by a loopback tunnel
(`crates/agora-desktop-tunnel`, no Tauri dependency, tested): the shell opens `127.0.0.1:<port>`, the webview loads
`http://127.0.0.1:<port>/`, and each connection is carried to the hub over TLS that trusts only the CA the user confirmed. The tunnel
copies bytes and holds no credential; it reads only the first request's head, and carries a connection only when its `Host` is
the tunnel itself (`127.0.0.1:<port>` or `localhost:<port>`), so a page on another name cannot reach the hub through it by DNS
rebinding (threat model T22). The fingerprint to confirm is printed by `agora hub fingerprint` (not `agora hub code`, which
does not print one). The webview's origin includes the port, and the page's storage (the device key of decision 4, the sign-in)
is per origin, so the shell keeps one fixed port per hub in its settings. The tunnel admits up to 64 concurrent connections, including
ones still opening. At capacity, new connections wait in the operating system's listen queue. Dropping the tunnel closes its
listener and cancels active connections, including WebSocket streams.

On macOS, closing the window hides it (2026-12-04, t-395): the app keeps its tunnel and the hub's page running, so decision 5's
notifications keep coming while the window is out of sight, and the Dock icon or a notification's click shows it again. Quit (⌘Q)
ends the app. Tauri reports a Dock click only as `RunEvent::Reopen`, a variant it declares on macOS only, so the shell tells it by its
name in `Debug` rather than with a `cfg` outside `agora-platform`; a Tauri that renamed it would leave a Dock click doing nothing,
never break the app. Windows and Linux keep closing the app with its window.

## Consequences
- One client, one translation set; desktop quality is web quality plus a small native layer.
- Needs a signing story per platform (Apple notarization, Windows code signing) that costs money and accounts only the maintainer has;
  unsigned builds are published as such until then.
- Linux webview support depends on the distribution's WebKitGTK; documented as a limit.
- Reversible: removing the shell leaves the web client untouched.

## Alternatives considered
- **Electron:** bundles a browser (large downloads and its own update burden) for no feature the shell needs.
- **A native client (Rust UI):** a second client to keep in step with the web one; ADR-0005 rejected it.
- **PWA only (ADR-0046 on desktop):** installable today, but cannot pin a private CA and has no menu-bar or hidden-window notifications.

## Amendment A (Accepted 2026-11-26, roadmap M6.7): the hub's page may ask the app for a notification, and nothing else

**Why.** M6.7 asks for the app's own notification when an agent finishes or needs you, with the rules the web window uses for its
sounds since #1227. Only the page knows those events (the agents' states and the Needs you list come over its own connection), and the
page's title, which the shell reads for decision 5, carries the number of approvals only. Decision 2 gives the page no command, so the
app could not be told. Also, `agora_platform::desktop_notify` posts as Script Editor on macOS (so the Mac got no notification) and never
reports a click.

**Accepted** (the maintainer, 2026-11-26).

1. **One command for the hub's page, `notify_agents`.** Decision 2 stays for everything else: no file system, no shell, no other
   command of the shell's, no plugin command.
   (Amendment B adds a second, `open_hub_in_browser`; the hub's page may call these two and nothing else.)
   - `capabilities/hub-page.json` grants only `allow-notify-agents`, to the main window, for `http://127.0.0.1:*` (the loopback tunnel).
     The command also checks that the page is at the current tunnel's own port.
   - Every shell command now has its own permission (`build.rs`), and the shell's local screen is granted its five by name
     (`capabilities/default.json`), so no remote page can reach any of them.
2. **The page names an event; the shell writes the words** (`apps/desktop/src-tauri/src/notify.rs`).
   - The page sends a list of `{kind: "finished" | "needs-you", agent: <id>, name?: <name>}`. The shell reads at most 32 events and
     drops anything else.
   - The text is a fixed phrase in the system's language (`locales/<lang>/desktop.ftl`). It includes the agent's name only when the name
     is plain: letters, digits, spaces and `. _ @ · -`, at most 24 characters, the page's own `plainName`. Otherwise the text says
     "An agent".
   - The id is at most 512 bytes with no control character. It is never shown. The shell keeps it for its 16 newest notifications, so a
     click can open that agent (`#/agent/<id>`).
   - Nothing is returned to the page.
3. **The shell holds the rules the page also holds:**
   - at most one notification every 2 s, and what comes meanwhile becomes one notification: the most urgent first (needs you, then
     waiting approvals, then finished), naming one agent or counting several;
   - only while the window is hidden, minimized or not focused, checked again when it is shown;
   - nothing the page asked for in safe mode (`--safe`, the menu, or `?safe` in the page's address).

   The page's title count of approvals (decision 5) goes through the same rate rule, so a new approval and its agent's "needs you"
   become one notification.
4. **A plugin's frame cannot reach it.** ADR-0114 frames are sandboxed, opaque origins under `connect-src 'none'`. Tauri drops an IPC
   request that does not carry its invoke key. The frame has two ways to send a request, and both fail:
   - **The custom-protocol request** (`ipc://localhost`, or `http://ipc.localhost` on Windows) is stopped by the frame's
     `connect-src 'none'`. Even if it were sent, it would carry the frame's `null` Origin, which Tauri cannot parse, so it would be
     refused.
   - **The webview's message channel:** on Linux (WebKitGTK `TopFrame`) and macOS (`forMainFrameOnly`), the key is only in the top
     frame. On Windows, wry 0.57 adds Tauri's scripts to every frame, the key included. There the frame's message would have to reach
     wry, but wry listens only for messages from the top document (`CoreWebView2.WebMessageReceived`), not from a frame.

   This rests on reading Tauri 2.12 and wry 0.57. It has not been tried in a running app on each system.
5. **The notifier is Tauri's official notification plugin** (`tauri-plugin-notification` 2.8.1, used from Rust only; the page is granted
   none of its commands). It posts as the app on macOS (as Terminal in a development run), Windows and Linux, and it reports a click,
   which brings the window forward and opens the agent. The same plugin now shows decision 5's approval count, so macOS gets it too.
   Permission is the system's own; the plugin asks nothing on a desktop. macOS is expected to ask the person when the app first posts
   (not tried yet); Windows and Linux follow the user's notification settings.

**What it costs.**

- A remote page can now call one of the shell's commands. The worst a compromised hub could do with it (T55 already gives such a
  hub the page) is show an app notification at most every 2 s, using the shell's fixed words and a plain name of at most 24 characters,
  and open an agent's view of the page itself when clicked.
- The plugin also replaces the page's `window.Notification` with its own, which needs a command the page is not granted. So inside
  the app the page's browser notifications do nothing, and the Needs you card's notification switch points to the app's own (App
  notifications).
- Tauri's plugin and its notifier (`notify-rust`, `zbus` on Linux, `mac-notification-sys` and `tauri-winrt-notification`) are new third-party
  code in the app only (decision 7; `cargo deny` covers them). `deny.toml` records three advisories for the zbus 5 sub-crates
  (RUSTSEC-2026-0370, -0371, -0372). They are "unmaintained" only because zbus 6 took them in as modules, and the plugin still uses
  zbus 5.
- On Windows the approvals notification no longer posts through PowerShell but under the app's own identity, which the installer
  registers. An app unpacked without running the installer may show none (not tried yet).
- An app built before this one has no such command. A page from a newer hub asks it once, with no event, and keeps to the browser's
  notifications when it is refused.

## Amendment B (Accepted 2026-12-05, t-2321): the hub's page may ask the app to open the hub in the person's browser

**Why.** A preview cannot show in the app (t-395, 2026-12-04). The app's page is `http://127.0.0.1:<tunnel>/`, and the tunnel passes
that `Host` on unchanged. The hub lets a preview in only on its own address and port (ADR-0088), so every entry is refused
(`preview.unavailable`, `no_origin`), and the pane told the person to open Agora at its own address, which the app cannot do. The page
knows only the tunnel's address, never the hub's.

**Accepted** (the maintainer, 2026-12-05, to agent-191: "adr lere önerdiğin her şeye katılıyorum", recorded in
`docs/backlog/decisions.md`, ae84844fa: "the desktop app says previews open in the browser (option (a))"; that option names "one shell
call to open the address").

1. **A second command for the hub's page, `open_hub_in_browser`.** It takes no arguments and returns nothing but a stable code
   (`refused` when there is nothing to open). The shell opens only `https://<hub>/`, built from the remembered hub's `host:port` (or
   `[v6]:port`) in `hub.json`, through `agora_platform::open_url`. An address that does not read back as exactly that (a user, a path,
   a query, a fragment, no port) opens nothing. The page cannot name an address.
   - The same checks as `notify_agents`: the main window only, the page at the current tunnel's own port. It is allowed in safe mode
     (it opens Agora itself, no plugin).
   - At most one open every 2 s (`busy` otherwise).
   - `capabilities/hub-page.json` grants `allow-notify-agents` and `allow-open-hub-in-browser`, nothing else. The shell's local screen
     is not granted the new command.
2. **The Preview pane in the app** says previews open in the person's browser and offers **Open Agora in the browser**. It enters and
   opens no preview in the app. The person signs in in the browser as that browser's device and opens the preview from its pane, as the
   preview's opener. No entry ticket leaves the page, as before.
3. **Previews inside the app** (the tunnel carrying the preview ports, option (b) of the decision) wait until people ask for them.

**What it costs.**

- A remote page can call a second shell command. The worst a compromised hub could do with it (T55 already gives such a hub the page)
  is open the person's own hub address in their browser, at most once every 2 s. The opener runs on its own thread, and the window
  never waits for it.
- An app built before this one has no such command. Its button says the app could not open the browser, and the person opens Agora in
  the browser by hand.

## Amendment C (Accepted 2026-12-06, t-967): the hub's page may ask the app to zoom

**Why.** On Windows and Linux the app has zoom only in its View menu. A native Ctrl accelerator would win over the page, so Ctrl+- would
never reach a terminal program again; it is undo in shells and editors. On macOS ⌘=, ⌘- and ⌘0 are native accelerators, but ⌘+Shift+=
(the ⌘+ that other apps show) does nothing, because a native menu item takes one accelerator. The page knows what has the keyboard, and
the shell does not ([options](../reviews/2026-12-06-desktop-decisions.md), item 1).

**Accepted** by the maintainer on 2026-12-06, to agent-191: "önerileri onaylıyorum". This approved option (c) of the desktop decisions
and is recorded in `docs/backlog/decisions.md` (5e4663ed5).

1. **A third command for the hub's page, `page_zoom { step }`.**
   - `step` is `in`, `out` or `reset`. Any other word is refused, and the page can name no level.
   - The shell applies the View menu's own steps: 10 % at a time, from 50 % to 300 %; reset is 100 %. The menu and the command share one
     level.
   - The answer is nothing, or a stable code: `refused` (not the main window's page at the current tunnel's port, or not a step), or
     `busy` (within 50 ms of the last step taken, which still lets a held key repeat).
   - It works in safe mode, because zoom is not a plugin.
   - `capabilities/hub-page.json` grants it beside the two others. The shell's own screen does not get it.
2. **The page's keys.** In the app only (the shell's IPC is present), the page listens on the window.
   - **Windows and Linux:** while no terminal has the keyboard, Ctrl+= (with or without Shift, and the keypad's +) zooms in, Ctrl+-
     (and the keypad's -) zooms out, and Ctrl+0 (and the keypad's 0) resets. Inside a terminal these keys stay the program's, and the
     View menu stays the way to zoom there.
   - **macOS:** ⌘+Shift+= zooms in anywhere, a terminal included, because no ⌘ key reaches a terminal program (`reachesPastTerminal`).
     ⌘=, ⌘- and ⌘0 stay the menu's native accelerators.
   - A key the page handles is not passed on (`preventDefault`). A browser never sees any of this.
3. **What it costs.**
   - A remote page can call a third shell command. The worst a compromised hub could do with it (T55 already gives such a hub the
     page) is zoom the window in or out within 50–300 %, at most 20 steps a second. The person resets it with the menu or ⌘0.
   - An app built before this one has no such command. Its page's zoom keys do nothing there, as before.
   - The keys and the command are checked by unit tests (`apps/web/src/net/desktopZoom.test.ts`, the shell's `main.rs` and `zoom.rs`).
     In the built app on macOS 27 (t-4396, 2026-12-08), key events sent the way AppKit routes a key press (`NSApplication.sendEvent`,
     the kit's in-app driver) showed that ⌘+Shift+= reaches the page next to the native ⌘= item. The page takes it (`preventDefault`)
     and zooms one step a press, to 110 % and then 120 %, with no second step from the menu. This holds outside a terminal and with a
     terminal focused, where the focus stays and the shell gets nothing. ⌘= never reaches the page (the menu zooms), and ⌘- and ⌘0
     still work.

## Amendment D (Accepted 2026-12-07, t-3844): on macOS the title bar is drawn over the page, and the page may drag its window

Status: Accepted 2026-12-07 (the maintainer, 2026-12-07, to agent-191: "1-5 evet", item 3). t-3844 builds it.

**Why.** With the window shell (t-3703) the app's window is the shell's top bar, its icon bar and its places. Measured on macOS 27
(t-3844, [the review](../reviews/2026-12-macos-desktop-shell.md)):
- the native title bar is a 32 px strip of its own above the shell's 44 px top bar, holding only the traffic lights and the title;
- it follows the system's appearance, not the page's: with the page on Dark and macOS on Light, a light strip sits over a dark window,
  and the shell cannot tell it otherwise, as it reads nothing from the page;
- a Mac app with a sidebar draws its traffic lights in its own top-left corner, over its content (Mail, Notes, Xcode).

**Proposed decision.**
1. **macOS only.** The main window uses the transparent, full-size title bar (`titleBarStyle: Overlay`, hidden title). The traffic
   lights sit in the shell's top bar, vertically centred in it, above the icon bar. The window keeps its title (the Window menu,
   Mission Control and the Dock read it). Windows and Linux keep their native frames.
2. **Nothing is ever under the traffic lights.** The app's initialization script (beside `NEW_WINDOW_LINKS`) sets two CSS variables on
   the page: the title bar's height and the traffic lights' width. The hub's page uses them where it knows them (the shell's top bar
   leaves the width free at its start; a page without the shell leaves the height free at its top). A page that does not use them (a
   hub from before this, the shell's own connect screen) gets a plain top inset from the same script, so an older hub never draws
   under the buttons.
3. **The drag area is the page's.** The shell's top bar marks its empty parts `data-tauri-drag-region`. Tauri's own drag script (Tauri
   2.12.7, `window/scripts/drag.js`) turns a press there into `plugin:window|start_dragging`, and a double-click into
   `plugin:window|internal_toggle_maximize` (on macOS on the mouse-up, as the system does). `capabilities/hub-page.json` grants
   exactly those two, `core:window:allow-start-dragging` and `core:window:allow-internal-toggle-maximize`, and nothing else of the
   window plugin. Buttons, the search field and the crumb inside the bar stay clickable (the script skips them).

**Threat note** (T55: a compromised hub already gives the window its page).
- `start_dragging` moves the page's own window, and only while a mouse button is held: AppKit drags with the current mouse event
  (`performWindowDragWithEvent:`). A page that calls it with no button held is expected to move nothing; that is measured in the build
  step, and if it does move the window, the command is refused unless the page's last mouse-down is under 500 ms old.
- `internal_toggle_maximize` zooms the window or returns it, as the green button does. A hostile page could flip it repeatedly; that is
  an annoyance, ended by quitting, and the person sees it.
- Neither reaches another window, another app, the file system, the network, a process or a setting. Neither carries data from the
  page. A plugin's frame is an opaque origin and cannot call either (as Amendment A).
- The drag regions are the page's to mark, so a hostile page can make any part of its window a drag area. Its own clicks then stop
  working; that harms only the page itself.

**What it costs.**
- Two more window commands for a remote page (5 in all), each a window-frame action.
- The shell's top bar and a page without the shell need the two variables (web: `apps/web/src/shell/shell.css`, a page frame rule);
  the desktop needs the title bar style, the traffic lights' place and the script (`apps/desktop/src-tauri/src/main.rs`).
- Full screen hides the title bar: the variables become 0 there, and the page's top bar fills the top again.
- Checked by a person at an unlocked Mac, in both themes: the traffic lights beside the icon bar with no overlap, a drag from the top
  bar's empty part, a double-click zoom, full screen and back, and an older hub's page.

**Alternatives considered.**
- *Keep the native title bar* (today). No new grant; the strip stays, and so does the light strip over a dark page.
- *A transparent title bar with the page's colour behind it* (`titleBarStyle: Transparent`). No new grant, but the 32 px strip stays
  above the shell's top bar, and the shell still cannot know the page's colour without reading from the page.
- *A native drag strip the shell lays over the top bar.* No grant, but it would take every click in that strip, the shell's buttons
  included, or it would have to know where the page draws them.

**Recommendation** (agent-67, t-3844): yes. It is the only way the traffic lights sit beside the icon bar, and it also ends the light
strip over a dark page, for two window-frame actions the person can already do with the window's own buttons.

*Built (t-3844):* as decided, with two narrowings and one addition, all macOS only (`apps/desktop/src-tauri/src/titlebar.rs`).
- The two commands are Tauri's own and cannot check the current tunnel, as the shell's commands do. So their grant is not in
  `capabilities/hub-page.json` with its port pattern: the shell adds it when a tunnel opens, for that tunnel's exact origin
  (`http://127.0.0.1:<port>`), the main window and macOS only. A grant cannot be taken back while the app runs; the window still goes only
  to the current tunnel's page.
- The page that does not take the variables is pushed down by the band's height, and an older page's full-height frame (`.shell`,
  `.ide`) is shortened by the same, so its bottom stays in view.
- The connect screen, which no longer has a title bar to drag by, gets `start_dragging` for a strip under the buttons: a local grant,
  for the shell's own screen only.
- Measured on macOS 27 behind a locked screen (the review): both commands answer the tunnel's page and nothing else of the window plugin
  does; a real plugin frame has an opaque origin, no Tauri internals, and its raw IPC request is stopped by its policy; the values follow
  the zoom. At an unlocked Mac, with real mouse events: the top bar's empty part drags the window and a double-click zooms it, a drag
  that starts on a control does not, full screen sets the values to 0, and `start_dragging` called with no button held leaves the window
  where it is, so the 500 ms guard was not needed.

## Amendment E (Accepted 2026-12-07, t-3979, t-4082): on Windows the shell's top bar is the window's title bar

Status: Accepted 2026-12-07 (the maintainer, to agent-191, ~20:00 EET: "Amendment E evet, devam et"). Proposed by white/agent-85 in
[the proposal](../reviews/2026-12-07-adr-0048-amendment-e-proposal.md), which keeps the full reasoning, costs and alternatives. Item 6 was
refined the same day (agent-191, under the maintainer's acceptance); item 4 was decided after its measurement (the maintainer: "Böyle
yap"). Built in 0.3.60 by t-4082.

**Why.** The maintainer, looking at the Windows app: the system's title bar above the shell's own top bar only takes room ("hem title vs
ile zaten yer kaplıyoruz"). t-3979's first step removed the View/Help menu bar; this removes the title bar.

**Decision.**
1. **Windows: the page may take the system's caption away.** The window starts with the system's title bar. When the shell's top bar is
   shown, the page claims the frame (`window_frame`, below) and the app sets the window undecorated, keeping the page's area as large as
   it was (so the saved size never grows by a title bar from one run to the next). Undecorated, the window keeps `WS_CAPTION`,
   `WS_SYSMENU` and its resize edges (tao): the system menu, with the app's **Open in Safe Mode**, stays.
2. **The drag area costs no grant.** The shell's top bar marks itself `app-region: drag` and every control in it `no-drag`. WebView2
   (`IsNonClientRegionSupportEnabled`, which wry turns on) hands those parts to the system as caption, so the system moves the window,
   maximizes it on a double-click, snaps it at an edge or corner and shows the system menu on a right-click, also while the page's script
   is busy.
3. **The window's own buttons are the page's.** Minimize, maximize/restore and close sit after Lock at the top bar's end: 46 px wide, the
   system's glyphs (Segoe Fluent Icons, or MDL2 Assets on Windows 10), close in the danger colour on hover. They call Tauri's own
   `minimize`, `toggle_maximize` and `close`. The middle button's Restore is read from the window's own geometry, so no other command is
   needed. Close is the window's close as before: the app ends and keeps its place.
4. **No Snap layouts flyout on the page's maximize button.** The flyout appears only over a part that answers `HTMAXBUTTON`. Chromium has
   no `app-region` value for it, and WebView2's window answers `HTCLIENT` over the button (measured), so it cannot appear there. Win+Z and
   dragging to an edge or corner still snap. The proposal's own-window fallback (an overlay window answering `WM_NCHITTEST`) was not taken:
   the maintainer chose the frame without the flyout over the tinted title bar and over an overlay window.
5. **Keyboard and the system menu stay.** Alt+Space (also with the keyboard in a terminal), Alt+F4 and Win+arrows work as with the
   system's frame.
6. **(refined) A page that does not claim the frame keeps the system's title bar.** The app gives the title bar back when a page loads and
   does not claim the frame within 3 seconds, and when the page gives it back. So an older hub's page, an error page, an unreachable
   hub, safe mode and the shell's own connect screen keep the system's title bar, and no page is ever left without a way to move and close
   the window. The page draws its buttons only once the app answered yes to its claim; a browser, another system or an older app answers
   no or refuses, and nothing changes. The accepted text had an initialization-script strip with three buttons instead; a script that
   draws into the page and calls the app was not wanted (as Amendment D's), so the native frame is the fallback.
7. **Linux keeps its native frame**; closing its frozen-page gap (a header-bar menu button) is a later step.
8. **macOS** is Amendment D.

**Grants.** `window_frame(own: bool)` is the shell's own command: it takes only the bool, answers only the main window's page while it is
the current tunnel's, and answers false on every system but Windows. It and Tauri's `core:window:allow-minimize`,
`core:window:allow-toggle-maximize` and `core:window:allow-close` are granted when a tunnel opens, for that tunnel's exact origin, the main
window and Windows only (`apps/desktop/src-tauri/src/winframe.rs`, beside Amendment D's `titlebar::grant`), never in
`capabilities/hub-page.json`. Nothing is granted to the shell's own screen.

**Threat note** (T55: a compromised hub already gives the window its page). The three window commands act on the page's own window: a
hostile page could close the window (the app ends, as its close button does) or minimize it again and again, an annoyance the person
sees, ended by quitting. A hostile page can toggle the frame with `window_frame`, an annoyance only. `app-region: drag` needs no command:
a page that marks itself all caption only stops its own clicks. None of them reaches another window, another app, the file system, the
network, a process or a setting, or carries data from the page. A plugin's frame is an opaque origin and calls none of them.

*As built, against the accepted text* (all equal or stricter; agora-ac's review): the window starts decorated and the page takes the
caption away through a fourth shell command, `window_frame` (the bool only), instead of `decorations: false` at creation; the grant is a
run-time capability pinned to the tunnel's exact origin, not `capabilities/hub-page.json`; and a page that does not claim the frame gets
the system's title bar back (3 s after it loads, 10 s after it starts if it never finishes) instead of point 6's initialization-script
strip. Snap layouts (point 4): measured that the flyout cannot appear on the page's button, and built without it, as the maintainer chose.

*As built, item 7* (t-4131, measured on gmktec-ubuntu, GNOME Shell 50.1 on Wayland, GTK 3.24.52, WebKitGTK 2.52): **Open in Safe Mode**
is the app's GTK application menu, which GTK shows as a button with the app's icon at the start of the title bar it draws itself (the
`appmenu` slot of GNOME's button layout `appmenu:close`). The title bar stays GTK's own and keeps its height: 37 px with and without the
menu, where a header bar of the app's own with a menu button measured 47 px, so the header bar was not built and no tray icon was
needed. The window manager's keys, its window menu and a double-click on the title bar are unchanged, and F10 still reaches the page. With
the hub's page busy in an endless loop, the item (activated through the accessibility interface) started the app again with `--safe`, the
hub opened at `?safe`, and WebKit ended the busy web process; a language change renames the item. Where the window manager draws the frame
(an X11 session, a desktop that asks for server-side frames) GTK would put the menu in a menu bar inside the window: the window's
`show-menubar` is off, so nothing appears there and `--safe` stays the way in. `agora-platform` links no GTK: it finds the few GLib, GIO
and GTK 3 functions in the running process (`gtkmenu.rs`), so the node and the hub are unchanged.

*Built (t-4082):* measured on WHITE (Windows 11, WebView2) in the built app. Undecorated, the window keeps `CAPTION|SYSMENU|SIZEBOX` and
its system menu with Open in Safe Mode; WebView2 answers `HTCAPTION` over the top bar's empty parts (also while the page spins) and
`HTCLIENT` over its controls and the window buttons; the top edge answers `HTTOP`; maximized, the visible frame equals the monitor's work
area; the page's buttons minimize, maximize and restore (the middle button's name follows) and close (the app ends); a page in the old
frame gets the title bar back after 3 s with the same inner size, and the shell takes it again; two launches keep the same inner size. By
hand (the person, on the measurement build with the same frame and drag area): dragging from the empty top bar, a double-click, edge and corner snapping, the system menu on a right-click, and
Alt+Space with the keyboard in a terminal. Not measured: two displays at different scales, high contrast.

## Amendment F (Accepted 2026-12-08): `agora` opens the desktop app, Linux gets a package, and the installers ship with each release

Status: Accepted 2026-12-08 (the maintainer, to agent-191: "tamam onaylıyorum", answering "linux dahil agora desktop ortamını cli modunda
acacak komut nerede"). Proposed by agent-191 the same day.

**Why.** On 2026-12-08 the maintainer looked for the command that opens the desktop app from the command line, on Linux too, and found
none: `agora --ui` takes `tui`, `web` and `none`, the app is started only by its own launcher, Linux has no packaged app at all (`desktop.yml`
builds NSIS and DMG and only compiles on Linux), and no release carries an installer, so after the 0.3.60 update both people's desktop
windows still ran old builds and showed the old frame until the installers were built and installed by hand.

**Decision.**
1. **`agora --ui desktop [--save]`, and `agora desktop` for short,** open the installed desktop app on this machine's hub, the way `--ui web`
   opens the browser; `--save` keeps the choice in `machine.toml` (`ui = "desktop"`) for later runs of `agora`. The app gets the hub's address
   on its command line (`--hub URL`), so its first run needs no address typed; a saved hub of its own is not overwritten without the person
   choosing it. When no app is found, `agora` says where to get it and opens the browser instead; it never installs anything by itself.
   Finding the app is platform code (`agora-platform`): the per-user install folders on Windows, `/Applications` and `~/Applications` on
   macOS, and on Linux the AppImage in `~/.local/bin` or `~/Applications`, then a `.desktop` entry named for the app.
2. **Linux gets a package:** `desktop.yml` builds an AppImage (and a `.deb`) beside NSIS and DMG; WebKitGTK stays a documented requirement.
3. **The installers ship with each release:** the release workflow builds the three desktop packages on the tag and attaches them with the
   same `.sha256` and release-key `.sig` as the `agora` binaries. `agora update` names the matching installer when the installed app is older
   than the node, and installs nothing by itself (that stays the person's step, as the OS asks for it).

**Not changed.** The app stays a thin shell around the hub's page (this ADR's decision), with no new grant to the page; signing with an
OS code-signing identity is a separate decision.

## Amendment G (Accepted 2026-12-08): the install scripts can install the desktop app too (`--desktop`)

Status: Accepted 2026-12-08 (the maintainer, to agent-191: "evet --desktop seçeneğini de ekleyin", answering whether install.sh and
install.ps1 should also install the desktop app). Proposed by agent-191 the same day.

**Why.** After Amendment F the installers ship with each release, but the install scripts set up only the `agora` program; the desktop
app is a second, manual download on every machine and every update.

**Decision.** `install.sh --desktop` (or `AGORA_DESKTOP=1`) and `install.ps1 -Desktop` also install the release's desktop app for this
system, with the same checks as the program: the installer's `.sha256` and its release-key `.sig` (`ssh-keygen -Y verify`, `--unsigned`
only as for the program), and nothing changes before both pass. Never as root or administrator:
- Linux x86_64: the AppImage, made runnable, in `~/.local/bin` beside `agora` (or the folder `--dir` names), where `agora desktop` finds
  it. The `.deb` needs root and stays the person's own step; the script says so.
- macOS arm64: the `.dmg` mounted read-only (`hdiutil attach -nobrowse`), `Agora.app` copied to `/Applications` when the person may write
  there, else `~/Applications`, then detached; a running app is not replaced (the script says to quit it and run again).
- Windows x64: the setup run silently for this user (`/S`), as Amendment F's per-user install; a running app is left alone the same way.
- A system with no desktop installer in the release (Linux arm64, macOS on Intel) says so and installs the program alone.
Without the option nothing changes. `agora update` stays as Amendment F says: it names the installer and installs nothing.

**Proof.** CI's release-install job (t-4509) runs the scripts with `--desktop` / `-Desktop` into scratch folders on Linux, macOS and
Windows and checks the app's version where the system lets it be read.

**Amendment H (Accepted 2026-12-16, t-8934): the install scripts install the desktop app by default.** Accepted: the maintainer asked
for it on 2026-12-16 ("Agora Desktop'un da install içinde kurulmasını isterim"), relayed by the leader on card t-8934. The scripts
install Agora Desktop wherever the release has one, to be turned off with `--no-desktop` / `-NoDesktop` (`AGORA_DESKTOP=0`). `--desktop` / `-Desktop` stay and now mean "required": where the app cannot be installed they stop
instead of leaving it out. The checks are Amendment G's, unchanged, and a failed check still refuses the whole install before anything
changes (a bad installer is never waved through for being optional). In the default mode the app is left out, with one line, when the
script runs as root (`install.sh`; the Windows script never refused an elevated session and still does not), on a Linux machine with no graphical session (no `DISPLAY`, no `WAYLAND_DISPLAY`, and no X11 or
Wayland session installed under `/usr/share/xsessions` or `/usr/share/wayland-sessions`), for a release older than 0.3.61, and for a release whose installers are not published yet (the `.sha256` of the app is not there; once it is, every check must pass); a system
the release builds no installer for gets the program alone without a line. A running app never makes the install fail (macOS leaves the
bundle as it is and says so; a running AppImage keeps its file until it closes). `agora update` is as Amendment F says.

**Note (2026-12-09, t-4727).** The hub page's commands are no longer granted by `capabilities/hub-page.json` (`http://127.0.0.1:*`), as
Amendments A to E say. When a tunnel opens, the shell grants them at run time for that tunnel's page only,
`http://127.0.0.1:{port}/{index.html}?` (`nav::page_pattern`, `hub_page_grant`), and the window grants of Amendments D and E use the same
pattern. This narrows how the grant is made, not what it grants: a plugin's frame page from the same origin is not granted
([the round's record](../reviews/2026-12-09-evidence-audit-desktop-surface.md), F1804).

## Amendment H (Accepted 2026-12-11, t-5509): the hub's page may ask the app for its own version and release page

Status of this amendment: **Accepted** 2026-12-11 (the maintainer, 2026-12-11, to agent-224: "evet", answering decisions 23, 24 and ADR-0175). Proposed by agent-227 for t-5509's C4 (ADR-0019
Amendment C, accepted 2026-12-09).

**Why.** C4 has the desktop app say that a newer desktop app is out, with a link to that release. The page that would say it is the hub's
page. That page knows the hub's version and the releases the hub knows of (`ReleaseList`), but not the app's own version, so it cannot
compare the two. The app's version is in its About box only.

**Decision.** A fourth command for the hub's page, `app_release`, granted beside the other three (`HUB_PAGE_COMMANDS`, at run time
for the tunnel's page only):
- It takes nothing. It answers the app's own version (its package version, as About shows it) and the page where releases are listed,
  `https://github.com/<owner>/<repo>/releases`, a constant in the shell. The page links to `<that page>/tag/v<version>` for the
  release it names.
- It opens nothing and reads no file. The link opens in the person's browser as any web link from the page does (`nav`: `Nav::Open`).
- The shell's own screen does not get it.
- An app built before this one refuses the command. Its page then shows no desktop line, as before.

The window shows it in Settings › About. A "Desktop app" row gives the app's version. When the newest release the window knows of is
newer than the app (the hub's own version, or one the hub knows of or keeps; a preview only to an app that runs one), the row adds
"{version} is out" with a link to its release page. Only the owner of the whole hub sees `ReleaseList` (Amendment C), so for anyone else
the row shows the version alone. There is no toast, and no download (C4's verified in-app download stays a later step under its own
review).

**What it costs.** A remote page can read two constants from the shell. A compromised hub (T55 already gives it the page) learns the
app's version, which it could also guess from its behaviour. It cannot use the command to reach anything else.

**Alternative considered.** An initialization script could set a read-only global (`window.<name> = { version, page }`) with no command
at all. That gives every page and frame the window loads the same two constants, outside the grant that limits the other commands to the
tunnel's page, and its test is weaker. The command is recommended.

## Local flow permission (ADR-0178)

The current tunnel's main page may call `open_flow_settings` with a machine id to check availability or open the packaged confirmation.
The app matches the id, hub address and pinned CA against the live identity in the running node's data folder. The hub's page never
passes a setting or path. Only the bundled page in the `flow-policy` window has the local permissions to read and save the choice.

## Amendment I (Accepted 2026-12-19 with ADR-0194, t-11083): the hub's page may ask the app for a preview's loopback mirror

Status of this amendment: **Accepted** 2026-12-19 as the amendment [ADR-0194](0194-previews-inside-the-desktop-app.md) names as its slice 5
(the maintainer, about 10:30, relayed by agent-224: "önerilerine evet"). It supersedes Amendment B's option (b): previews inside the app no longer wait.

**Why.** Amendment B sent every preview to the person's browser. The maintainer asked for previews inside the app, with element selection.

**Decision.** Two more commands for the hub's page, granted beside the others for the tunnel's page only (`HUB_PAGE_COMMANDS`, now seven):
- `preview_mirror_open(port, ticket)` starts a loopback listener for that preview's pool port, enters it with the single-use ticket over the
  pinned CA, keeps the entry credential inside the app, and answers the mirror's port; it fails with `refused`, `limit`, `port`, `ticket` or
  `entry`. `preview_mirror_close(port)` ends it. At most 16 mirrors; they end when the person switches hub, forgets it, or the app ends.
- The page frames `http://127.0.0.1:<mirror>/` with the frame's `sandbox` unchanged (no top navigation, no popups that escape). The shell's
  navigation rule lets a mirror's port load in a frame and never as the window's page. A page from an older app, or an app that refuses,
  keeps the browser fallback of Amendment B.
- Nothing else changes: the page still gets no file, process or network command, and the mirror is not a general proxy (it carries one preview's
  origin only). Threat model: T160.


## Amendment J (Accepted 2026-12-20, t-11721) — images dropped on the desktop window

The maintainer accepted this amendment as drafted ("ikisine de evet", relayed by agent-224, about 03:15).

[ADR-0199](0199-pasting-images-to-agents-chat-prompts-and-terminal-panes.md) accepts dropping an image on an agent pane. Tauri owns the native drop on desktop, so the page receives paths and the drop point from the shell. Keep pasting paths into panes on this machine. A pane on another machine can use the existing attachment flow once it has the selected image.

- On a native drop into the hub page, the shell issues a drop id for up to six paths from that drop. The current hub page in the main window can call `read_dropped_image(drop_id, index)` once per slot, within ten seconds. The command accepts no path. Replacing the drop or navigating the window discards the old slots. The command's grant is scoped to the current tunnel's main page, as for the other desktop commands.
- The shell opens the selected file without following a link, checks that the opened file is regular, and accepts only PNG, JPEG, GIF, or WebP by the header bytes. It refuses a file larger than 8 MiB, including one that grows during the read. The page gets bytes as a binary IPC response. The page retains the existing basename from the drop event and checks the bytes again in its usual attachment flow.
- Like a drop into a browser, a drop into the desktop hub page makes the supported image available to that page (T55). The page decides which pane received the drop. The shell can attest that a file came from the native drop, while the page controls the target displayed for it. No pending slot can be used to select another file.
- A hub page from before this amendment ignores the drop id and keeps pasting local paths. An app from before this amendment still shows the existing note when an image is dropped on a remote pane.

## Amendment K (Proposed 2026-12-26, t-601): the hub's page may ask the app whether macOS keeps this Mac off the local network

Status of this amendment: **Proposed**. It waits for the maintainer, together with [ADR-0019 Amendment F](0019-updates-and-version-skew.md)
(the same trouble seen from another machine). Nothing of it is built.

**Why.** macOS can take the Local Network permission from the `agora` program, after an update or by hand. The machine's node then cannot
reach a hub on the local network, while the desktop app on that same Mac, a program with a permission of its own, still can. The person
sits at the Mac, sees this very Mac as Offline, and is told no reason. The node knows it: it notes the system's refusal in `hub-link` in
its data folder, and `agora status` reads it. The window only guesses, from an update it watched itself.

**Proposed.** One more command for the hub's page, granted beside the others for the tunnel's page only (`HUB_PAGE_COMMANDS`):

- `own_link()` takes no arguments and answers `{ machine, kept_off }`, or nothing. `machine` is this machine's id at the hub, `kept_off`
  whether macOS keeps its node off the local network now. Never the system's text, an address, a path or any other reason for a lost link.
- It answers only when all of these hold, else nothing: the call is from the main window's page at the current tunnel's port; the node's own
  link folder names the same CA the window has pinned (`drop::local_node`), so a node that belongs to another Agora is not spoken of; and the
  node answers on its local socket, because a node that was stopped leaves its last note behind.
- `kept_off` is true only for the note "unreachable" with the refusal macOS gives (`link_state::no_route`), on macOS. A hub that is off, a
  wrong address or no network at all is false.
- The page asks only while it shows the card of an Offline Mac, once when the card appears and again when that Mac's state changes. Nothing
  runs in an idle app, and the shell never looks by itself.

**What the person sees.** The callout of today on that machine's card. Its text says "It has not come back since it restarted to update",
which need not be true here; it becomes what holds in both cases: "It cannot reach your Agora. On that Mac, allow “agora” in System
Settings › Privacy & Security › Local Network, then restart Agora on that Mac." The words change in the step that builds this, not before.

**Older and newer.** An older app has no such command and a browser no shell: the window does as today. A page from an older hub never asks.

**What it does not cover.** Someone who looks from another machine or in a browser (ADR-0019 Amendment F), and an app that is itself kept
off the local network, which says so on its own screen already.

**What a hostile page could gain.** The page of a hub the person already joined learns its own machine's id, which it has, and one bit about
that machine's network permission. It cannot name a file, a machine or an address, and nothing is changed or opened. Threat model: T173.

**Alternative considered.** The shell calls a function of the page by itself, as for a dropped or saved file: no new command, but it would
have to read the note again and again, which wakes an idle laptop.
