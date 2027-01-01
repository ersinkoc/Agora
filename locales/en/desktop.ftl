# The desktop app's own words (apps/desktop): its menu, its notifications and its connect screen (t-11056). The hub's page has its
# own (web.ftl).

desktop-menu-help = Help
desktop-menu-safe-mode = Open in Safe Mode
desktop-menu-settings = Settings…
desktop-menu-view = View
desktop-menu-zoom-in = Zoom In
desktop-menu-zoom-out = Zoom Out
desktop-menu-actual-size = Actual Size
desktop-menu-manual = Manual
desktop-menu-release-notes = Release notes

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

# Local flow permission (ADR-0178)
desktop-flow-title = Flow permission
desktop-flow-intro = Allow flows to do the following on this machine.
desktop-flow-off = Off
desktop-flow-give = Assign tasks to agents
desktop-flow-give_and_check = Assign tasks to agents and run checks
desktop-flow-off_help = This machine takes no new work from flows. Running checks stop. Queued tasks return to the board. Agents continue working on tasks they’ve already received. To stop the flow now, use Stop on the board.
desktop-flow-give_help = Agents can receive tasks here. Checks stay off.
desktop-flow-give_and_check_help = Flows can also run commands in the agent’s working folder.
desktop-flow-last_confirmed = Couldn’t confirm the save. Last confirmed permission
desktop-flow-save = Save permission
desktop-flow-saved = Saved. The Machines page will update when this machine reports the new permission.
desktop-flow-changed = This setting changed while the window was open. Close it and open it again.
desktop-flow-failed = The local permission could not be read or saved. Check that the machine is connected and that Agora is up to date.

# The connect screen (apps/desktop/ui/shell.js, t-11056): the window's own words, in the window's UI vocabulary — "hub" is an
# internal word (vocabulary.test.ts), so the screen speaks of your Agora. The fingerprint is named as the hub's record names it
# (Certificate fingerprint, web.ftl), and the commands stay as literals, as the hub's record keeps them: before a window exists
# they are the one place the number and the certificate file come from.
desktop-connect-title = Connect to your Agora
desktop-connect-intro = Enter your Agora's address and get its certificate.
desktop-connect-address = Your Agora's address
desktop-connect-ca = CA certificate
desktop-connect-discover = Get it from this address
desktop-connect-discovering = Reading your Agora's certificate…
desktop-connect-ca-help = Get it from the address above, or run agora hub ca on the machine your Agora runs on and paste what it prints. agora hub ca path says where the file is.
desktop-connect-compare-fetched = Compare it with the certificate fingerprint “agora hub fingerprint” prints on the machine your Agora runs on.
desktop-connect-confirm-fetched = The fingerprints match
desktop-connect-certificate-changed = This certificate differs from the one already shown or saved for this address. Compare the new fingerprint before connecting.
desktop-connect-address-error = Enter your Agora's address with its port, for example hub.example.com:7443.
desktop-connect-certificate-unavailable = This address did not provide a usable certificate. Check the address or paste the certificate from the machine your Agora runs on.
desktop-connect-confirm = Check that this certificate fingerprint matches the one “agora hub fingerprint” prints on the machine your Agora runs on, then connect.
desktop-connect-connect = Connect
desktop-connect-failed = Could not connect. Check the address and the certificate.
desktop-connect-badca = Get or paste the certificate for this address, and check its fingerprint before you connect.
desktop-connect-unreachable = Your Agora did not answer. Check the address and that it is running.
desktop-connect-kept-off = macOS kept this app off your local network. If your Agora is running, turn this app on in System Settings > Privacy & Security > Local Network, then try again.
desktop-connect-untrusted = The connection could not be verified. Check the address, and compare the certificate fingerprint with the one agora hub fingerprint prints on the machine your Agora runs on.
desktop-connect-asked = “agora desktop” filled this in for your Agora on this machine. Check the fingerprint against the one it printed, then connect.
desktop-connect-askedca = The certificate file “agora desktop” named could not be read as a certificate of at most 64 KB. Paste your Agora's ca.pem here.
desktop-connect-askedother = “agora desktop” asked for another Agora: { $hub }. The address and certificate above are the Agora this app connected to before.
desktop-connect-useother = Use { $hub } instead
desktop-connect-askedca2 = “agora desktop” asked for this Agora with another certificate. The certificate above is the one this app trusted before.
desktop-connect-useca = Use this certificate instead
desktop-connect-busy-fallback = Your Agora's usual local address is busy, so the app opened it on another one for this run. It will ask you to sign in again.
desktop-connect-cancel = Cancel
desktop-connect-edit = Edit
desktop-connect-cut = Cut
desktop-connect-copy = Copy
desktop-connect-paste = Paste
desktop-connect-select-all = Select all
