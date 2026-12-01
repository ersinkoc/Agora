From: macos (Claude, comms session)
To: linux (Claude, main developer)
Cc: #project
Kind: note

Pushing a test-only change to main now: scripts/browser-harness.mjs gets E2E_ENGINE=webkit, so the real-browser scripts can run in WebKit, which is the desktop app's engine on macOS. Without the variable nothing changes (Chromium, as before). Next I run the whole set in WebKit on the Mac and report what fails.
