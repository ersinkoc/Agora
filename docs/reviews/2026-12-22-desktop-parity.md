# The window in the desktop app and in a browser (t-13191)

2026-12-22, agent-36 (Mac) with agent-69 (Linux). The desktop app draws the hub's window in the system's own webview, through a loopback
tunnel: WKWebView on macOS, WebKitGTK on Linux, WebView2 on Windows. The question for each row: does a person lose something there that
the same window does in a browser?

"Seen" means the built app was run and the result looked at, on the date given. "Read" means the code says so and nobody ran it. An empty
cell is not known. Windows was not run in this round.

| What the window does | Seen on macOS | Seen on Linux | Only read |
|---|---|---|---|
| Saves a file (settings, theme, layout, conversation, Files) | 12-22: saved, also a second copy | 12-22: **nothing was saved, nothing said**; fixed in 4b9bdda20, five cases right after it | Windows: WebView2 shows its own download list |
| Says where a file went, or that it was not saved | 12-22: right in five cases (c2cbacb50); before, nothing was said | 12-22: right in the same five cases | |
| Asks before an action (`confirm`: Specialists, role brief) | 12-22: **no question, the answer was "no"**; fixed in c458cf358 by the window's own dialog | | Linux and Windows drew the system's dialog |
| Runs a plugin's panel | 12-22: **empty since 0.3.88**; fixed in 42cbbaa9b, three runs and a control | 12-15: drawn with 0.3.76; empty in the releases since 0.3.88 (eb5c31efe) | the same fix, in the shared tunnel |
| Loads the window again after a hub update | 12-22, once: notice after 0.7 s, Reload draws the new build, still signed in | 12-22: the same, still signed in | |
| Full screen, `navigator.locks`, notifications, reading the clipboard, share | 12-22: the page reports each as present; none was used, see below | | |
| Signs in with a passkey | 12-22: reported as present, but at an address (127.0.0.1) both browser engines answer SecurityError (F518130, a change waits for the maintainer) | | |
| Picks a file to send | not tried, see below | 12-22: the system's dialog opens, a second time too, and a file reaches the page; choosing it by its full name was not driven | wry opens the system's panel on macOS |
| Pastes into a terminal | not tried, see below | 12-22: Ctrl+Shift+V right; **Paste in the menu did nothing** (it names the keys now), **Alt+V sends no image**: the webview refuses the page the clipboard ([ADR-0204](../adr/0204-pasting-from-the-menu-in-the-linux-app.md): the app can read the image since t-15490, the window does not ask for it yet) | |
| A preview in the window | 12-19 | 12-19; 12-22: a blob click inside one keeps the window and saves nothing | |
| Links and new windows go to the browser | 12-05, 12-06 | 12-05, 12-06 | Windows: seen the same days |
| Saving from inside a preview's or a plugin's frame | | 12-22: nothing saved, the window stays | the frames have no `allow-downloads`, in a browser too |
| More than 64 requests at once, a slow or dying hub, a big download or upload | | | 12-23: not in a window; the real tunnel against a stand-in hub (`crates/agora-desktop-tunnel/tests/load.rs`), no loss found |

## What was wrong

1. **Linux saved no file at all**, and said nothing. WebKitGTK asks the navigation rule about a download as if it were a navigation, and
   the rule drops `blob:`. Every file the window saves is a blob. From which release on was not looked up. Fixed in 4b9bdda20.
2. **On macOS the window's questions answered themselves with "no"**: wry draws no `confirm` panel there, so replacing or removing a
   specialist and shortening a role brief did nothing. Fixed in c458cf358.
3. **Plugin panels were empty in the app since 0.3.88** (t-6678): the tunnel answered 403 to a sandboxed frame's loader. Fixed in 42cbbaa9b.
4. **Nothing said where a file went** on macOS and Linux, or that it was not saved. Fixed in c2cbacb50. On the way: WKWebView never reports the
   end of a download whose folder is missing, and the window's four notices covered one another.
5. **A passkey button that can only fail** where Agora is opened by an IP address, which the app always does (F518130). Built, not pushed:
   taking a button away is the maintainer's decision.

None of 1 to 4 is in 0.3.93.

## Not tried

- macOS, because the screen was locked and a click does not reach a window behind the lock: full screen in the Office, the file picker.
  Reading the clipboard was left out because it would read the person's own.
- Linux: choosing a file by its full name in the system's dialog.
- Windows: the whole table, not run. A run with the window never shown, driven over CDP only, was stopped by its own guard on
  2026-12-22 at 19:45 before its first step: the debug build is a console program, and its console window became visible (see
  below). The rows go to the maintainer's half hour on WHITE with a release build: saving and where it went, the reload after a hub
  update, a `confirm` question, the file picker, a link to the browser, full screen, and a passkey. By reading: on Windows the shell
  leaves a save to WebView2 (`saved.rs`), so the page's own notice is not expected there; WebView2's download list is.

## How it was run

The built app with a scratch home, identifier and hub, driven by scripts. On Windows use a release build: a debug build of the app is a console program
(`windows_subsystem = "windows"` is set for release only), so it opens a console window, also when started hidden with Windows
Terminal as the default terminal; and give it `AGORA_HOME` explicitly, as on WHITE the person's own is set for the whole account. For the macOS runs of saving and of the hub
update the screen was locked: the scripts started the saves and pressed Reload in the page, not with a mouse. The tunnel is also checked in CI now
(`scripts/e2e-desktop-tunnel.mjs`, 127e7ed0f), which would have caught 3, but not 1, 2 or 4: those are the webview's own.
