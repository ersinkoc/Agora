# 0204. Pasting from the menu and pasting images in the Linux desktop app
Status: Accepted 2026-12-25 (the maintainer, in agent-305's window), as recommended: images only, no text. Not built yet.
Date: 2026-12-22

Proposed by agent-69 for t-13191 (agent-305 read the design). It would add to ADR-0048 decision 2 (what the hub's page may ask the app).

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

The app gets one new command for the hub's page, on Linux only: read the clipboard.

1. Only the hub's own page in the main window may call it, as with the commands it has today. Previews, plugins and pages from any
   other address are refused, and WebKitGTK's own question is still answered no.
2. It answers only within one second after a mouse press or a key in the window. The app sees that press itself (GTK); the page's word
   does not count.
3. It returns text, or one image as PNG of at most 8 MiB, the limit a dropped image has.
4. The window calls it in two places only, Paste in the menu and Alt+V, and only when the normal way was refused. What is pasted goes the
   same way as today, with the question about line breaks and the checks for images.
5. The reading code lives in `agora-platform`. It uses `gtk`, which the app already contains through Tauri.

**What the person gets.** Paste in the menu works, and a screenshot can be pasted into an agent. The image is the larger part: for text the
keys work, while for an image the ways left on Linux are saving it as a file and dropping that on the terminal, or attaching it in
the chat.

**What it costs.** Today the hub's page cannot read the clipboard on Linux at all. With this, a hub that was taken over could read it
right after any click or key in the window. The one second narrows that; it does not close it.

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
