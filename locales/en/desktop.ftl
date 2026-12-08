# The desktop app's own words (apps/desktop): its menu and its notifications. The hub's page has its own (web.ftl).

desktop-menu-help = Help
desktop-menu-safe-mode = Open in Safe Mode
desktop-menu-settings = Settings…
desktop-menu-view = View
desktop-menu-zoom-in = Zoom In
desktop-menu-zoom-out = Zoom Out
desktop-menu-actual-size = Actual Size

# The Mac menu bar's own items (apps/desktop/src-tauri/src/menu.rs); $app is the app's name.
desktop-menu-about = About { $app }
desktop-menu-services = Services
desktop-menu-hide = Hide { $app }
desktop-menu-hide-others = Hide Others
desktop-menu-show-all = Show All
desktop-menu-quit = Quit { $app }
desktop-menu-file = File
desktop-menu-close-pane = Close Pane
desktop-menu-reopen-tab = Reopen Closed Tab
desktop-menu-close-window = Close Window
desktop-menu-edit = Edit
desktop-menu-undo = Undo
desktop-menu-redo = Redo
desktop-menu-cut = Cut
desktop-menu-copy = Copy
desktop-menu-paste = Paste
desktop-menu-select-all = Select All
desktop-menu-full-screen = Toggle Full Screen
desktop-menu-window = Window
desktop-menu-minimize = Minimize
desktop-menu-maximize = Zoom
desktop-menu-bring-all-to-front = Bring All to Front

# t-4394: the app could not start, in the system's message box; $app is the app's name. desktop-start-busy: its window was refused
# because an instance just closed still held its data for longer than the app waited.
desktop-start-busy = { $app } could not open its window: an { $app } window that was just closed still holds its data. Wait a few seconds, then open { $app } again.
desktop-start-failed = { $app } could not start. Try opening it again.

# The app's own notifications (ADR-0048 Amendment A): fixed words with at most an agent's name, checked by the app. The title is
# notify-title (notify.ftl).
desktop-notify-finished-named = { $name } finished.
desktop-notify-needs-you-named = { $name } needs you.
desktop-notify-finished =
    { $count ->
        [one] An agent finished.
       *[other] { $count } agents finished.
    }
desktop-notify-needs-you =
    { $count ->
        [one] An agent needs you.
       *[other] { $count } agents need you.
    }
