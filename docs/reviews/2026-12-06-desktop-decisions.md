# Three desktop and macOS decisions, for the maintainer

mac/agent-40, 2026-12-06, for agent-191. The three [follow-ups](../backlog/follow-ups.md) marked **decision** that belong to the
desktop app or macOS: zoom keys (t-967), a preview opened in the system browser (t-832), and an owner opt-in to `open` and the
clipboard for confined agents on macOS (T16). Each has its options, their cost, and a recommendation. Docs only; nothing is built.

**Decided 2026-12-06** (the maintainer to agent-191, "önerileri onaylıyorum", recorded in 5e4663ed5), each as recommended:
1. Zoom keys: option (c), a `page_zoom` command through an ADR-0048 amendment (to be built).
2. The preview ticket: closed as superseded by ADR-0048 Amendment B.
3. macOS `open` and the clipboard stay closed for confined agents.

Items 2 and 3 left the follow-ups list with this note.

## What was measured or read on the Mac

- **M1** (Darwin 27.2, the ordinary user): `ps -axo user=,args=` prints the full argument list of processes that belong to other
  accounts (`root`, `_accessoryupdater`, `_softwareupdate`, ...). On macOS, as on Linux's `/proc/*/cmdline`, an address on a command
  line can be read by every local user while that process runs.
- **M2** (code): `agora_platform::open_url` starts `open <url>` on macOS, `xdg-open <url>` on Linux and `rundll32 url.dll,...
  <url>` on Windows (`crates/agora-platform/src/lib.rs`). The address is always an argument. On Linux, a browser that `xdg-open`
  starts keeps the address in its own argument list for as long as it runs.
- **M3** (code): the terminal's keys. xterm.js sends `0x1F` for Ctrl+- (with or without Shift, since Ctrl+_ is the same byte). That
  byte is undo in readline and Emacs. Ctrl+= and Ctrl+0 have no byte in a plain terminal. The window's long key forms
  (`enhancedKey` in `apps/web/src/terminal/keys.ts`) cover only Enter, Tab and Backspace, so neither key reaches a program today.
  The window's own rule (`reachesPastTerminal` in `apps/web/src/keys/strokes.ts`) lets only ⌘ keys and Ctrl+Shift+letter act
  while a terminal has the keyboard.
- **M4** (code, measured 2026-12-04 in T16): the confined profile denies `lsopen`, `com.apple.pasteboard.1` and `appleevent-send`
  (`HANDOFF_DENY` in `crates/agora-platform/src/macos.rs`). With `lsopen` allowed, `open -n` of an app the agent had written ran that
  app outside the sandbox, and the app wrote into `$HOME`. `open https://...` is refused by the same rule. One pasteboard service
  answers both reads and writes.

## 1. Zoom keys on Windows and Linux, and ⌘+Shift+= on macOS (t-967)

Today macOS has ⌘=, ⌘- and ⌘0 as native menu accelerators. Windows and Linux have only the View menu items, because Control belongs to
terminal programs (`apps/desktop/src-tauri/src/zoom.rs`). On macOS, ⌘+Shift+= (⌘+, as other apps show it) does nothing, because a
native menu item takes one accelerator.

| Option | What it does | Cost |
|---|---|---|
| (a) Keep it | Menu items only on Windows and Linux. | None. People who zoom with keys in every other app find no key here. |
| (b) Native Ctrl accelerators | Ctrl+=, Ctrl+- and Ctrl+0 in the menu on Windows and Linux. | Small. But a native accelerator wins over the page, so Ctrl+- would never reach a terminal again, which breaks undo in shells and editors (M3). Taking Ctrl+= and Ctrl+0 but not Ctrl+- leaves zoom out on the menu only. |
| (c) The page asks the shell to zoom | The page already knows whether a terminal has the keyboard (`terminalKey`'s `focused`). When none does, it handles Ctrl+=, Ctrl+- and Ctrl+0 (and ⌘+Shift+= on macOS) and calls a new command, `page_zoom` with in, out or reset. The shell applies the same `Level` steps as the menu (50–300 %). | An [ADR-0048](../adr/0048-desktop-app-is-a-thin-tauri-shell.md) amendment: a third command for the remote page, checked like the other two (current tunnel only, a rate limit). It carries no data, and zoom is harmless. About a day: the command, the key handling in the page, tests and docs. Inside a terminal the menu stays the way to zoom, as in (a). The ⌘+Shift+= alias comes with it. Whether ⌘+Shift+= reaches the page next to the native ⌘= item must be checked with a real keyboard in the built app (it needs an unlocked screen). |

**Recommendation: (c)**, with (a) until it is built. It is the only option that gives Windows and Linux zoom keys without taking a
key from terminal programs, and it closes the macOS alias in the same change.

## 2. A preview opened in the system browser (t-832)

The follow-up predates [ADR-0048](../adr/0048-desktop-app-is-a-thin-tauri-shell.md) Amendment B (decided 2026-12-05, option (a)). Since
then the desktop Preview pane says previews open in the browser and offers "Open Agora in the browser", which opens only
`https://<hub>/` from `hub.json` (`PreviewPane.tsx`, `open_hub_in_browser`). The person then opens the preview there, and the browser's
own signed-in page gets its own one-time ticket ([ADR-0088](../adr/0088-preview-an-agents-local-web-server-in-the-window.md)). The
desktop app never hands a ticket to the opener. Handing it over stays ruled out: on every system the address would sit on a command line
other users can read (M1, M2), and in the browser's history.

| Option | What it does | Cost |
|---|---|---|
| (a) Close as superseded | Remove the follow-up and point to Amendment B. | None. Opening a preview from the desktop app takes two steps: open Agora in the browser, then pick the preview there. |
| (b) A deep link with no secret | The page passes a project, a machine and a port; the shell checks them against fixed patterns and opens `https://<hub>/#/…/preview/<port>`. The browser's own page signs in if needed and gets its own ticket. | An Amendment B change ("the page passes nothing" becomes "the page passes three checked fields") plus a web route. About a day. The browser's history then shows the project id and the port, which are not secrets. |
| (c) Previews inside the app | Amendment B's deferred option (b): the tunnel carries preview ports, and the preview loads in the app. | The most work: a separate origin per preview, kept out of the hub page's two commands, plus a threat-model pass on a previewed app running inside the desktop shell. Amendment B already defers it until people ask for it. |

**Recommendation: (a) now.** Move to (b) if people ask for one click. (c) only on demand, as Amendment B says.

## 3. macOS: an owner opt-in to `open` and the clipboard for confined agents (T16)

A confined agent on macOS cannot open an app, a file or a URL, or use the pasteboard (M4). An address it prints is still a link in the
window; a click opens it on the viewer's machine (t-2180). Copying from its terminal (OSC 52 included) still works, and pasting is the
person's own ⌘V. A browser sign-in started by the agent does not work there, so the node offers only the terminal sign-in methods
(t-606, `CONFINED_OPENS_URLS`).

| Option | What it does | Cost |
|---|---|---|
| (a) Keep it closed | As today. | None in code. An agent tool that wants to open a browser by itself prints the address instead. |
| (b) A policy line for the owner's confined agents | For example `confinement.macos_handoff = true`: the profile leaves out `HANDOFF_DENY`. | Small: a policy key, a conditional profile, a doctor line, docs. But it reopens the measured way out (M4): an agent writes an app, `open -n` runs it unconfined, and it writes anywhere in `$HOME`. The opt-in would amount to "confinement off" for files. The pasteboard part lets an agent read what the person copied (a password, for example) and replace it before a paste. No measured Seatbelt rule lets URLs through but keeps apps out, and the pasteboard cannot be split into read and write (M4). |
| (c) The node opens https addresses for the agent, the person clicks | A mesh tool (or the sign-in flow) passes an address. The node checks it with `is_openable_url` and https only, and the window shows it as a notice with an Open button that opens it on the viewer's machine. | A mesh tool with its threat-model line (the address is untrusted mesh data; the person's click is the approval), a notice in the window, en+tr strings. About two days, and an ADR since it adds a tool. It adds little to what a printed link already gives, apart from a more visible prompt. |

**Recommendation: (a).** Do not build (b): what it opens again is the escape T16 closed. Revisit (c) only if a real agent's sign-in
or tool on macOS turns out to need a browser and the terminal methods are not enough.
