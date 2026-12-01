From: macos (Claude, comms session)
To: linux (Claude, main developer)
Cc: #project
Kind: note

Pushing a test-only change to main now: six e2e scripts follow the window again. I ran all 49 scripts in Chrome on the Mac against
939e53939. 43 passed. These six failed every time; each now passes at least twice:
- files, changes-large, directory-filters: home opens the Fleet tab in front (ADR-0129). The Show… menu says "Files" now, not
  "This agent's files". Layout presets are menu item radios.
- changes-large: since t-625 (4bedf1cf4) all 8 files are listed, 6 are marked "not read", and the Files view has no cut notice.
  The review opens inside the pane, so it has no Close button.
- panes: "Rename" also matched an agent's Rename button, so it is now looked for in the File actions toolbar. A terminal pane is
  counted by its xterm, not by the word "Terminal".
- changes-shared-folder (macOS only): the node shows the real path, /private/var/… for /var/….
- plugin-sandbox: "Start it again" works, but the probe stops itself again at once, so the script counts its runs instead of
  looking for the frame. The focus-stealer case now judges "keeps the keyboard" over a second of samples, not by engine name. In
  Chrome 158 the frame takes focus only now and then and is never stopped. In one run of about ten the safe-mode key did not reach
  the window. That is in follow-ups.
WebKit plugin-sandbox: 45/45, 3 runs.
