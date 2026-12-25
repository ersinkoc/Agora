# 0204. Pasting from the menu and pasting images in the Linux desktop app
Status: Accepted 2026-12-25 (the maintainer, in agent-305's window), as recommended: images only, no text. The app's part is built (t-15490); the window's call follows.
Date: 2026-12-22

Proposed by agent-69 for t-13191 (agent-305 read the design). It adds to ADR-0048 decision 2 (what the hub's page may ask the app).

## Context

In the desktop app on Linux, two ways to paste do not work: **Paste** in the right-click menu, and **Alt+V** for an image. Ctrl+Shift+V
with text works. Seen on 2026-12-22 in the built app with a scratch hub; on the same terminal the page's clipboard read was refused each time.

- **Why.** WebKitGTK asks the app before it lets a page read the clipboard. Our app does not answer, and no answer means no.
- **Why not simply say yes.** That yes would hold for the whole window, and the question does not say which part of the window asks. The
  window also shows previews (web pages an agent made) and plugins. After a click inside a preview, that page could read the clipboard,
  and what is on it is often a password.
- **Elsewhere.** By their documentation, macOS shows a small Paste button first, and WebView2 on Windows asks for permission. Not tried here.

Already done, whatever is decided: a refused Paste says which keys to press, instead of doing nothing.

## Decision

The app gets one new command for the hub's page, on Linux only: read an image from the clipboard.

1. Only the hub's own page in the main window may call it, as with the commands it has today. Previews, plugins and pages from any
   other address are refused, and WebKitGTK's own question is still answered no.
2. It answers only within one second after **Alt+V**, the image key, pressed alone. The app sees that key itself (GTK); the page's word does
   not count, and one press gives one answer. The proposal had any mouse press or key here; see "Narrower than proposed".
3. It returns one image as PNG of at most 8 MiB, the limit a dropped image has. With plain text, or a password manager's mark, on the
   clipboard it returns nothing, and does not say why.
4. The window calls it in one place only, Alt+V, and only when the normal way was refused. The image goes the same way as today, with the
   same checks.
5. The reading code lives in `agora-platform`. It looks GTK up in the running app, so the node and the hub link nothing new.

**What the person gets.** A screenshot can be pasted into an agent with Alt+V. Until then the ways on Linux were saving it as a file and
dropping that on the terminal, or attaching it in the chat. For text the keys work; Paste in the menu goes on naming them.

**Narrower than proposed.** With any click opening the second, a hub that was taken over could take a copied image at the person's next
click anywhere. With Alt+V alone it can do so only when the person asks for an image. The price: Paste in the menu cannot bring an image.

**What it costs.** Before this the hub's page could not read the clipboard on Linux at all. With it, a hub that was taken over can take the
image on the clipboard after the person pressed Alt+V, also where no pane takes images. That narrows the risk; it does not close it.

## Alternatives considered

- **Build nothing.** The menu names the keys, images stay as they are. No new power for the page. This is the choice if a taken-over hub
  that reads a password weighs more than pasting screenshots.
- **Images only.** The same command without text. A copied password is text, so most of the danger goes, and with it the smaller gain.
  Not all of it: a copied image can be a screenshot of a password manager, a bank page or a private chat, and such an image could be
  read. It would have to be on the clipboard just then, which is rarer than a copied password. Paste in the menu would go on naming
  the keys.
- **Let WebKitGTK say yes.** Few lines, but previews and plugins could read the clipboard too. Rejected.
- **Ask in a dialog each time.** Safe, but two steps for a paste that Ctrl+Shift+V does in one.

Recommendation: **images only**. It gives what is missing and keeps copied passwords, though not every private image, out of
the page's reach.

## Consequences

- Tests: the command is refused from a preview, a plugin, another port and the app's own screen (the test for the present commands is
  extended); refused without a press, and after more than a second; an image over the limit is refused. A run in the built app on Linux.
- The threat model gets a row for it. macOS and Windows do not change.

## As built (t-15490)

The command is `read_clipboard_image` (`apps/desktop/src-tauri/src/clip.rs` holds the rule, `crates/agora-platform/src/gtkclip.rs` the
reading). It answers the PNG's bytes, `clipboard.not_pressed`, `clipboard.no_image` or `clipboard.too_large`.

- The formats on offer are asked for first. Only when `image/png` is among them, and no plain text, is that one format read. HTML beside an
  image, as a browser's "copy image" gives it, is no obstacle and is not read. The header is checked; nothing is decoded, stored or logged.
- GTK holds the whole image in the app's memory before its size is known. Only the answer to the page is limited.
- WebKitGTK hands a key the page made nothing of back to the window, with the event's first time, often after the key was released. The app
  knows it by that time. Without this a page could get two images for one press (20 for 10 in the test run).
- A held key counts once. A key that another program sent to the window, and one whose time does not move on (some tools that type for a
  person say 0), does not count: the program in the terminal then gets Alt+V as before.
- A program that does not hand its clipboard over is given two seconds. The wait is on a thread of its own, and the window goes on drawing.
- The app was run on X11 and on Wayland (sway), each on a virtual display with its own clipboard. GNOME was not tried.
