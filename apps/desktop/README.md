# Desktop client

A thin Tauri shell around the hub's page (ADR-0048). It asks for a hub address and the hub's CA certificate once, shows the
certificate's fingerprint for the user to compare with `agora hub fingerprint`, makes one TLS handshake with the hub trusting only
that certificate (a hub that does not answer or is not signed by it is reported on the connect screen and not remembered), and then
opens the hub's own page. The connection goes
through a loopback tunnel (`crates/agora-desktop-tunnel`) that trusts only that CA. The page receives only the shell commands listed in ADR-0048, ADR-0178 and ADR-0194 (a preview's loopback mirror: `preview_mirror_open`, `preview_mirror_close`), and on Linux ADR-0204 (`read_clipboard_image`).

The saved loopback port keeps the page's sign-in and device key at the same origin. If that port is busy, the app uses another port
for this run only (which needs its own sign-in). The next start tries the saved port again, so the original sign-in returns once
that port is free.

This crate is its own Cargo workspace so that Tauri and its webview crates never enter the node, the hub or the main build.

```sh
cd apps/desktop/src-tauri
cargo check          # Linux needs: libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libayatana-appindicator3-dev librsvg2-dev
cargo run            # a window with the connect screen
```

On macOS, `src-tauri/Info.plist` adds `NSLocalNetworkUsageDescription` to the bundle: without it macOS refuses connections to a hub on the
local network and never asks (seen on macOS 27 with an unsigned bundle). Its text is English only for now.
`bundle.macOS.signingIdentity = "-"` signs the bundle ad hoc (no Apple account): a bundle that is only linker-signed has no stable
identity, so the permission the user grants never applies to it.

The window's title follows the page's, so the number of approvals waiting that the hub's page puts in its title shows in the taskbar.

**Flow permission** (ADR-0178): on the machine where the desktop app and node run, open **Machines → Manage → Flow permission → Change**.
The app checks the selected machine against the running node and its pinned hub. Choose a permission and click **Save permission** in the
local window. Install a matching version of the desktop app and the CLI. For a node using a custom data directory, launch the desktop
executable with `--node-data /absolute/path`. On other machines, use `agora node flow` locally.

**The menu bar** (`src-tauri/src/menu.rs`): on macOS the app builds the standard menus itself (the app's menu with Settings… <kbd>⌘</kbd><kbd>,</kbd>,
which opens the hub page's Settings, then Hide, Hide Others, Show All and Quit; File with Close Pane <kbd>⌘</kbd><kbd>W</kbd>, Reopen Closed Tab <kbd>⇧</kbd><kbd>⌘</kbd><kbd>T</kbd> and Close Window <kbd>⇧</kbd><kbd>⌘</kbd><kbd>W</kbd>; Edit; View; Window with Minimize, Zoom and Bring All to Front; Help). On Windows and Linux
the window has no menu bar (t-3979): zoom is the page's keys (below), and **Open in Safe Mode** is in the window's own frame: on Windows
in its system menu (Alt+Space, or a right-click on the title bar), on Linux in the menu button at the start of the title bar where GTK
draws it (GNOME on Wayland; ADR-0048 Amendment E item 7, t-4131). The menus' words follow the system language
(`locales/<lang>/desktop.ftl`, English or Turkish), and so do the items macOS adds to them itself (Start Dictation, Emoji & Symbols,
AutoFill), as the app's `Info.plist` lists both languages (`CFBundleLocalizations`).

**Panes and tabs on macOS** (t-3844): File's Close Pane (<kbd>⌘</kbd><kbd>W</kbd>) and Reopen Closed Tab (<kbd>⇧</kbd><kbd>⌘</kbd><kbd>T</kbd>)
run the hub page's own commands, as its Ctrl+W and Ctrl+Shift+T do in a browser, through `window.__agoraCommand`
(`apps/web/src/net/desktopCommand.ts`), which takes those two and Settings only. A terminal in focus still closes: <kbd>⌘</kbd> keys are
the app's on a Mac, never the program's. With no pane to close, <kbd>⌘</kbd><kbd>W</kbd> does nothing; on the connect screen it closes the window.

**The title bar on Windows** (ADR-0048 Amendment E): the application claims the frame once across its work screens, including Machines,
Activity, Settings, focused agents and narrow layouts. The desktop app sets the window undecorated with the page's area unchanged.
The current header's empty parts become the system's caption for moving, double-clicking, snapping and opening the system menu. The
header draws minimize, maximize/restore and close at its end. Sign-in, standalone demos and pages that do not claim the frame within
three seconds use the system's title bar, including older hub pages, safe mode and the connect screen. The Snap layouts flyout does not open on the page's maximize
button; Win+Z and dragging to an edge still snap.

**The title bar on macOS** (ADR-0048 Amendment D, t-3844): the window's title bar is drawn over the page (`titleBarStyle` Overlay, the
title hidden but kept for the Window menu, Mission Control and the Dock), with the traffic lights in the top-left corner, centred in the
shell's 44 px top bar (`src-tauri/src/titlebar.rs`). An initialization script gives the page `--agora-title-bar-height` and
`--agora-traffic-lights-width` (CSS pixels, so they follow the page zoom; 0 in full screen) through a style sheet of its own; it reads
nothing of the page and calls nothing. The shell's top bar leaves the width free and says so with `--agora-title-bar-inset: 0px`; any other
page (an older hub's, the connect screen) is pushed down by the band's height. A window as narrow as a phone shows the phone's top bar,
which does the same as the shell's: it is the band's height, clears the buttons and moves the window around its controls. The top
bar's empty parts move the window and a double-click on them zooms it (`data-tauri-drag-region`, Tauri's drag script): the page of the current tunnel gets exactly `start_dragging` and
`internal_toggle_maximize`, from a grant made when the tunnel opens and pinned to its exact origin (`titlebar::grant`), and the connect
screen gets `start_dragging` for its strip under the buttons. Windows and Linux keep their own frames and get neither grant.

**Closing the window on macOS** (<kbd>⇧</kbd><kbd>⌘</kbd><kbd>W</kbd>, its close button, File → Close Window) hides it, and the app runs on as Mac
apps do: the hub stays connected and its notifications keep coming. The Dock icon, opening the app again, or a notification's click
shows the window again; <kbd>⌘</kbd><kbd>Q</kbd> (Quit) ends the app. On Windows and Linux closing the window still ends the app.

**The window's size and place** are kept across starts, on every system (`src-tauri/src/place.rs`): the app saves them in
`window.json` beside `hub.json` half a second after a move or a resize ends, and when the window closes or the app quits, so a crash
keeps the last ones too. A maximized window comes back maximized, and full screen is not restored. A saved place that no display holds
now (a display that is gone) opens the window as before, centred at 1200 × 800, and a size larger than the display is made to fit it.

**The connect log** (`src-tauri/src/connectlog.rs`, t-4542): `connect.log` beside `hub.json` (on Windows
`%APPDATA%\dev.agora.desktop\connect.log`, on macOS `~/Library/Application Support/dev.agora.desktop/connect.log`, on Linux
`~/.config/dev.agora.desktop/connect.log`) gets one line for each start of the app and each hub connect, also printed on standard
error. A line is `<unix ms> pid=<pid> <event> key=value…`:
- `start asked=<hub|none>`: the app started, with the hub `agora desktop` asked for.
- `connect cause=<submit|saved|other> hub=<hub>`: the connect screen connects, because the person pressed Connect (`submit`) or to
  open the saved hub at start (`saved`); any other caller is `other`.
- `connected … saved=hub.json`: it connected and this process wrote `hub.json`; `connect-failed … code=<unreachable|untrusted|failed|other>`.

So a hub saved with nobody pressing Connect shows which process saved it and why, and two app processes show apart by their pids. Of
the hub's address only its scheme, host, port and path are written, as one line (a pasted link's `user:password@`, `?query` and
`#fragment` are dropped), never a certificate, token or page address. The file is the user's only, as `hub.json` is. Past 256 KiB the
old lines move to `connect.log.1`.

**A file dropped on the window** (`src-tauri/src/drop.rs`, `apps/web/src/net/desktopDrop.ts`; the maintainer's choice in
[the design note](../../docs/design/file-drop.md)): dropped on the terminal or the chat of an agent that runs on this machine, its
path is pasted at the cursor, in double quotes that every shell reads as one word, and followed by a space, with no Enter. Several files go on one line. A terminal
takes it through the same paste as <kbd>⌘</kbd><kbd>V</kbd>, and a chat puts it in the message box. "This machine" is the node in
`$AGORA_HOME` (default `~/.agora`) when its `link/ca.pem` is the hub CA the app pinned: then its `link/node-id` names this machine. A
pane on another machine, or a name that cannot be pasted safely (a line break, or a bidi or other invisible format character; `$`, `!`, a
backtick or a double quote, which some shell would still read inside the quotes; on macOS and Linux also `\`, on Windows also `%` and the
typographic quotes), says so and nothing is sent. A browser window gets no paths, so nothing changes there.

The page does not move past its edges in the app (`installDesktopStillPage`): macOS would bounce it even with nothing to scroll and show the
window's own ground behind it. In a browser it bounces as the browser does.

**View → Zoom In, Zoom Out, Actual Size** changes the whole page's size: <kbd>⌘</kbd><kbd>=</kbd>, <kbd>⌘</kbd><kbd>-</kbd>,
<kbd>⌘</kbd><kbd>0</kbd> on macOS. On Windows and Linux, <kbd>Ctrl</kbd><kbd>=</kbd>, <kbd>Ctrl</kbd><kbd>-</kbd> and
<kbd>Ctrl</kbd><kbd>0</kbd> while no terminal has the keyboard (the page's keys, ADR-0048 Amendment C); inside a terminal those keys stay the
program's, so click outside it first, or use **Zoom in**, **Zoom out** and **Actual size** in the command palette
(<kbd>Ctrl</kbd><kbd>Shift</kbd><kbd>K</kbd> from a terminal) (t-3985).
Zoom runs from 50% to 300%, in steps of 10%; Actual Size returns to 100%. It stays across Forget and reconnect, and resets to 100%
when the app restarts.

**Where the window goes** (`src/nav.rs`): only to the hub's page through the current tunnel (`http://127.0.0.1:<port>`) and to the
shell's own screen; any other navigation is refused (on macOS and Linux a frame's navigation is asked about too). A link the page
opens in a new window (`target="_blank"`, `window.open`) never makes a window: an `http` or `https` address that
`agora_platform::is_openable_url` takes goes to the system's opener (`open_url`: `open`, `rundll32`, `xdg-open`, exec'd with no
shell), anything else (`javascript:`, `data:`, `file:`, `blob:`, `about:blank`) is dropped. On Linux WebKitGTK asks about a
download as a navigation first, so a `blob:` of the hub's own page is let through there: that is how the page saves a file (t-13191).
Nothing here logs an address.

**Saved files are told** (t-13191). On macOS and Linux the shell tells the window when a download ends (`src/saved.rs`, `__agoraSaved`: the
file's name, its folder's name and whether it worked, never the path), and the window says it. A missing Downloads folder is made first.
On Windows, WebView2's own download list says it.

**Previews open in the browser** (ADR-0048 Amendment B, t-2321). The app reaches the hub through its own loopback tunnel, and the hub
lets a preview in only on its own address and port, so the app's Preview pane shows no preview. It says previews open in the person's
browser instead, with a button that asks the shell (`open_hub_in_browser`, the page's second command in `hub_page_grant`)
to open the remembered hub's own address, `https://<hub>/` from `hub.json`, in that browser. The page passes nothing, so it cannot
send the browser anywhere else. The person signs in there as that browser's device and opens the preview from its pane, as the
preview's opener. No entry ticket ever leaves the page.

Safe mode (no plugins, the built-in theme; `docs/ux/plugins.md`): **Open in Safe Mode** in the app's Help menu (the Mac menu bar's, with
<kbd>⌘</kbd><kbd>⌥</kbd><kbd>⇧</kbd><kbd>S</kbd>, the page's own key for it; on Windows the window's system menu, Alt+Space or a right-click on the title bar; on Linux the menu button at the start of the title bar
under GNOME on Wayland, while a desktop whose window manager draws the frame, such as an X11 session, has only `--safe`), and `--safe` at start (`cargo run -- --safe`;
on a Mac `open -a Agora --args --safe`). Both are the shell's, not the page's, so they work when a plugin has frozen the page: in WebKit
a plugin's frame runs on the page's own thread (threat model T63). The menu item starts the app again with `--safe` (a frozen page
never loads another address), and the hub opens at its start page with `?safe`. The menu's words are in `locales/<lang>/desktop.ftl`.

An unsigned Windows installer (NSIS) is built by the `windows-installer` job in `.github/workflows/desktop.yml` and kept as that run's
artifact; locally: `cargo tauri build --bundles nsis --config '{"bundle":{"active":true}}'` (tauri-cli 2.12). Windows SmartScreen warns
about it because it is not signed.

The `macos-dmg` job does the same for macOS: a disk image signed ad hoc, kept as the run's artifact (`desktop-macos-unsigned`); run
`xattr -d com.apple.quarantine` on the app after copying it out. An ad hoc signature is different for every build, and the webview keeps
the key that protects the page's stored keys (the device key the window signs approvals with) in the login keychain, readable only by the
build that stored it. So the first start of a new build asks for the login keychain password ("Agora WebCrypto Master Key"); "Always
Allow" applies to that build only. Rebuilds for testing use a fresh bundle id, or WebKit asks for the keychain behind a locked screen. Allow it: seen with the 0.3.4 image on macOS 27, after "Deny" the hub's page still opens, but
whether the window can still sign with its stored device key (approvals, grants, folder listing) is not tested. A Developer ID signature
(stable identity) removes the prompt. WebView2 on Windows keeps that key with the user's account and does not ask.

Notifications (ADR-0048 decision 5 and Amendment A, Accepted), through Tauri's notification plugin (`tauri-plugin-notification`,
used from Rust only), so they come from the app itself on every system (from Terminal in a `cargo run` on a Mac, which the plugin uses
for a development run):
- **Approvals waiting:** when the number in the page's title (`(N) Agora`) grows while the window is hidden, minimized or not focused,
  one notification gives the count only. This is always on, as before, and now on macOS too.
- **An agent finished or needs you:** off until the person turns on **App notifications** in the page's Settings (shown only inside the
  app). The page asks the shell through its command `notify_agents` (`hub_page_grant` in `src/main.rs`). It sends only the kind, the
  agent's id and its name. The shell writes the words itself from fixed phrases (`locales/<lang>/desktop.ftl`) and shows the name
  only when it is plain (at most 24 letters, digits, spaces and `. _ @ · -`). It keeps the id to open that agent when the notification
  is clicked. It never shows a notification the page asked for in safe mode.
- **One every 2 s at most**, for both kinds: what comes in a burst becomes one notification. It names the one agent, or counts
  several, the most urgent first: needs you, then approvals, then finished.
- **A click** brings the window forward and, for a notification about one agent, opens that agent (`#/agent/<id>`):
  - Linux: through the notification server's default action. GNOME on Wayland may refuse to raise a window that was not just used,
    and then shows "Agora is ready" instead.
  - Windows: only while the toast is on screen, not from the Action Center. An app run from `target/` posts as Windows PowerShell,
    and an installed one with its own identity.
  - macOS: the system brings the app forward itself, and the plugin reports the click.

  The click behaviour on macOS and Windows has not been tried on a real machine yet.
- **Permission** is the system's. The plugin itself asks nothing on a desktop. macOS is expected to ask the person when the app first
  posts, but this has not been tried with this build. On Windows and Linux the user's notification settings decide, and nothing is
  shown when they are off.
- **Windows, approvals waiting:** this used to post through Windows PowerShell. An app run from `target/` still does. An app run
  from anywhere else now posts under its own identity, which Windows knows only once the installer has registered it. So the app
  unpacked from the installer without running it (as in the 2026-11-21 review) may show nothing. Not tried yet.

Not done yet: signed installers and per-platform signing (needs
the maintainer's Apple and Windows accounts; unsigned builds are published as such).
The product name appears in `src-tauri/tauri.conf.json` (`productName`, window title) and `ui/index.html`; renaming is a change to those.

## Desktop icons

After changing `apps/web/public/icon.svg` or `apps/web/public/icon-16.svg`, run `scripts/desktop-icons.sh` from the repository root with Node.js and npm installed.
It uses the Tauri CLI to render the Linux PNGs, Windows ICO and macOS ICNS in `apps/desktop/src-tauri/icons/`.
Only the 16 px PNG, ICO and ICNS entries and the 16 px browser icon use the small drawing.
Commit the generated files with the SVG. Building the app uses the checked-in icons and needs no icon generator.
