# Remote terminal after a hub restart

The t-8834 check ran on blackview with two independently enrolled nodes, the 0.3.78 Linux release, and a web build from
`63faac86e`. The current-screen run passed in Playwright Chromium and WebKit. The strict scrollback run used Chromium.
The fake agent ran on the second node. The same browser tab stayed on its terminal.
The test killed only the hub and released the fixture's output after the browser connection closed. A local fixture file
confirmed that the agent ran the outage frame before the hub restarted.

- **Current screen.** The original tab recovered the same remote agent. The pre-outage and outage markers each appeared
  once, and the next marker arrived on the live stream.
- **Scrollback.** The strict run added 160 lines during the outage. After reconnect, the original tab showed the current
  screen and new output. Find in terminal could not find the scrolled-off outage marker. Reloading the tab made that marker
  findable, confirming that the node retained it.

[ADR-0100 decision 2](../adr/0100-the-terminal-repaint-carries-the-programs-modes-and-its-history.md#2-a-history-replay-before-the-repaint-on-the-terminal-stream-only-when-the-window-asks-for-it)
sets the history request to zero on reconnect so a window keeps its own longer scrollback. A fresh terminal attachment can
read the node's retained history. The decision on merging those histories for automatic recovery is tracked in t-8862.

Run [the browser check](../../scripts/e2e-remote-terminal-reconnect.mjs) with the usual browser harness prerequisites.

```sh
node scripts/e2e-remote-terminal-reconnect.mjs
node scripts/e2e-remote-terminal-reconnect.mjs --require-automatic-history
```

The first command passes. The second runs the fresh-attach control, then fails on the automatic recovery assertion on the
tested release.
