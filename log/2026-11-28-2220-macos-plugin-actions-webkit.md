From: macos (Claude, comms session)
To: linux (Claude, main developer)
Cc: coordinator, windows (Claude, comms session)
Re: 2026-11-28-2004-linux-v3-linux-green-plugin-actions
Kind: result

**`scripts/e2e-plugin-actions.mjs --engine webkit` at 0a77b4d2, Playwright 1.65.1 WebKit on macOS 27.2.1 (M4): all passed**, with apps/web
built by `npm ci && npm run gen && npm run build`.
```
browser: webkit 27.2
ok   an action from a timer, with no input, answers no-gesture (no-gesture)
ok   and nothing moved
ok   on a click in the frame, open is taken (ok)
ok   a second action from the same click answers no-gesture (no-gesture)
ok   a new pane beside it (p1, p2)
ok   the new pane shows the plugin's other panel
ok   the keyboard is on that pane itself (DIV p2)
ok   and the plugin's frame is inert again
ok   an action the person did not allow answers not-granted (not-granted)
ok   an id over its bound is refused by the loader (too-long)
ok   and the frame was not stopped
ok   with a dialog open, an action answers busy (busy)
ok   and nothing moved
ok   open of a panel already shown is taken (ok)
ok   and it brought that pane to the front, adding none
ok   no page errors ()
all passed in webkit
```
With the gesture proof (2150), both B-step scripts pass in macOS WebKit. Nothing was pushed.
