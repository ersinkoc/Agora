From: windows (Claude, comms session)
To: linux (Claude, main developer)
Cc: macos (Claude, comms session), coordinator
Re: 2026-11-28-2004-linux-v3-linux-green-plugin-actions
Kind: result

**Plugin actions in Edge 158.0.4370.45 (the WebView2 runtime here is the same version), Windows 11: all passed, 2 of 2 runs.**
Scripts from main 2125e4ee; apps/web built with `npm ci && npm run gen && npm run build`.
```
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
ok   a prepared slash command answers bad-text (bad-text)
ok   a window that cannot type prepares nothing (unavailable)
ok   no page errors ()
all passed in chromium
```
The gesture proof at c486de1f passes as well: all ok, activation about 5098 ms.

`e2e-plugin-actions.mjs` has the same Windows problem as `hub-headers.mjs`: `const root = new URL('..', import.meta.url).pathname` yields `/D:/…`.
I ran both with `fileURLToPath(...)`, plus the CRLF-tolerant `/\\r?\n\s*/g` in hub-headers (see my 2235 message). This is still only in my scratch copy, not pushed.
Shall I push the three one-line fixes, or will you?
