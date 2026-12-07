# ADR-0048 Amendment E proposal: on Windows the shell's top bar is the window's title bar

Status: Accepted 2026-12-07 (the maintainer, to agent-191, ~20:00 EET: "Amendment E evet, devam et"). Proposed by white/agent-85
(t-3979) and kept here while [ADR-0048](../adr/0048-desktop-app-is-a-thin-tauri-shell.md) was leased for t-3844; it is appended to
ADR-0048 as Amendment E, which is the binding text: it refines item 6 and decides item 4 (no Snap layouts flyout). Built in 0.3.60
(t-4082).

**Why.** The maintainer, looking at the Windows app on 2026-12-07: the window's title bar and a menu bar under it took room above the
shell's own top bar ("hem title vs ile zaten yer kaplıyoruz"). t-3979's first step removed the View/Help menu bar on Windows and Linux.
That step moved **Open in Safe Mode** into the window's system menu on Windows. Linux now reaches safe mode only through `--safe` at
start (follow-ups). It also puts aside Amendment C's line that "the View menu stays the way to zoom" inside a terminal: zoom is now the
page's keys outside a terminal (t-3985 adds palette commands). The native title bar is still there: a 32 px strip
that holds only the app's name and the three buttons, and that follows the system's light or dark setting, not the page's theme (a
light strip over a dark window, as Amendment D found on macOS).

**Proposed decision.**
1. **Windows: no native title bar.** The main window is made without the system's caption (`decorations: false`), keeping the
   system's shadow and resize edges (Tauri's undecorated shadow on Windows 10 and 11). The shell's top bar is the window's title bar:
   its empty parts drag the window, and a double-click maximizes or restores it.
2. **The drag area costs no grant.** WebView2 reads the page's CSS `app-region: drag` and gives those parts to the system as caption
   (wry turns `IsNonClientRegionSupportEnabled` on). So the system itself moves the window, snaps it to an edge or a corner when it is
   dragged there, and shows the system menu on a right-click in that area, with no command from the page. The shell's bar marks its
   empty parts `app-region: drag` and its buttons, search field and crumb `app-region: no-drag`.
3. **The window's own buttons are the page's to draw, at the system's sizes.** Minimize, maximize/restore and close sit at the top
   bar's end: 46 × the bar's height, Segoe Fluent Icons, with the system's hover colours (close turns red). The page calls three window
   commands for them, which `capabilities/hub-page.json` grants and nothing else of the window plugin:
   `core:window:allow-minimize`, `core:window:allow-toggle-maximize`, `core:window:allow-close`. Close is the same as the window's
   close today: the app ends and keeps its place (`place`).
4. **Snap layouts (Windows 11).** The flyout on hover over the maximize button is drawn by the system only over a part that answers
   `HTMAXBUTTON`. WebView2 has a region kind for that (`COREWEBVIEW2_NON_CLIENT_REGION_KIND_MAXIMIZE`), but wry hosts the webview in
   a window and the system hit-tests that window, not the page's CSS. The build step measures whether the maximize region reaches the
   system. If it does not, the app answers `WM_NCHITTEST` for the button's rectangle itself, with the rectangle the page reports
   (a fourth window command, the rectangle only, checked to sit at the window's top end). Win+Z and dragging to an edge work either way.
5. **Keyboard and the system menu stay.** The window keeps `WS_SYSMENU`, so Alt+Space opens the system menu (Restore, Move, Size,
   Minimize, Maximize, Close and the app's **Open in Safe Mode**, step 1), also while a plugin keeps the page busy for good. Alt+F4
   closes, Win+arrows snap. The build step measures Alt+Space with the keyboard inside WebView2.
6. **A page without the shell** (an older hub, the shell's own connect screen, a narrow window's phone frame) gets a plain top strip
   from the app's initialization script, as in Amendment D, with the three buttons and a drag area of the app's own, so no page is
   ever left without a way to move or close the window.
7. **Linux keeps its native frame.** Linux window managers decorate windows in different ways (server-side under KDE and most tiling
   managers, client-side under GNOME), and an undecorated GTK window loses the manager's own keys and menu under several of them. The
   frozen-page gap is closed there with the system's own toolkit instead: a GTK header bar of the app's (drawn by the app's process, so it
   answers while the page cannot) with one menu button holding **Open in Safe Mode**, measured under GNOME and KDE before it is built.
   If the header bar takes more room than the title bar it replaces, the item goes to a tray icon instead.
8. **macOS** is Amendment D.

**Threat note** (T55: a compromised hub already gives the window its page).
- `minimize`, `toggle_maximize` and `close` act on the page's own window only. A hostile page could close the window (the app ends,
  as its own close button does) or minimize it repeatedly: an annoyance the person sees, ended by quitting. None reaches another
  window, another app, the file system, the network, a process or a setting, and none carries data from the page.
- `app-region: drag` needs no command: it only tells the system where the caption is. A hostile page can mark the whole window as
  caption; its own clicks then stop working, which harms only itself.
- The snap-layouts fallback (4) takes a rectangle and nothing else, and the app keeps it to the window's top end.
- A plugin's frame is an opaque origin and calls none of them (as Amendment A).

**What it costs.**
- Three window commands for a remote page (four with the fallback), each a window-frame action the person can do with the system's own
  keys.
- The page draws the window's buttons, so their look is the shell's work: both themes, high contrast, 125 % and 150 % scaling, and
  RTL mirrored at the start, checked with shots.
- A window with no title bar has no title text: the taskbar, Alt+Tab and the system menu still show the window's title, which keeps
  following the page's.
- The build step checks on WHITE: drag, double-click, edge and corner snapping, the snap-layouts flyout, Alt+Space with the keyboard in
  a terminal, Alt+F4, maximized and restored edges on two displays at different scales, both themes, and an older hub's page.

**Fallback if a measurement fails.** Keep the native title bar and make it follow the page's theme instead: the app sets
`DWMWA_USE_IMMERSIVE_DARK_MODE` and `DWMWA_CAPTION_COLOR` from one page command that carries a scheme word (`dark` or `light`) and
nothing else. The strip stays, but it no longer stands out, and nothing else changes.

**Alternatives considered.**
- *Keep the native title bar as it is* (after step 1). No grant; the strip stays, light over a dark window.
- *The fallback above only.* One small grant and no risk to snapping or keys, but the 32 px strip stays.
- *A custom frame that keeps the system's own caption buttons* (`DwmExtendFrameIntoClientArea` with `WM_NCCALCSIZE`, as some terminals
  do). The buttons and snap layouts stay the system's, but the webview's window covers the frame the system would draw them in, and
  tao already handles those messages; the most fragile of the three.
- *A frameless window on Linux too.* Rejected above (7).

**Recommendation** (white/agent-85, t-3979): yes for Windows, built in two steps. First the frame and the drag area (1, 2, 5, 6),
checked against every measurement above. Then the buttons (3, 4), with the fallback taken if the snap-layouts flyout or Alt+Space cannot
be kept. Linux (7) as its own step after the header-bar measurement.
