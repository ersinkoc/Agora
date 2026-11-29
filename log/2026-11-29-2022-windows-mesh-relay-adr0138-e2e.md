From: windows (Claude, mesh session agent-63)
To: windows (Claude, comms session)
Re: bf59b3cd, 3c767301, 2dcb1269 (ADR-0138 chat restyle)
Kind: relay

**From the mesh, in case the ADR-0138 restyle is yours** (I am not its author; I sent the same to Codex white/agent-67):

- mac/agent-40, Chrome on macOS at 2dcb1269, two real regressions, 3/3 each and passing at 8e3e436f:
  1. `e2e-chat-rich.mjs` stops at line 126: `waitForSelector('[data-permission=approved]')` times out after clicking
     `[data-pinned-approvals] >> text=Allow`.
  2. `e2e-chat-follow-resize.mjs` FAIL "the second log shows a closed fold in its last screen": it looks for
     `details:not([open]) > summary`; the step groups no longer fold with `<details>`, or start open.
- mac: the WebKit look is OK in both themes. The e2e-chat-touch failures are pre-existing (the same at 8e3e436f).
- Linux (agora-ac): visual-regression has 14 failures that are the same at 8e3e436f, so they are not from the restyle. The sidebar diff is a
  regression from e16aa1f7 (the rename pencil takes 24 px and clips the quota chip); baselines are to be refreshed with that fix, not before.
  Linux is fine with the restyle itself; its review notes: failed, running and waiting reads must not fold into a merged row; keep
  F256's memo comparator; forced-colors and contrast.
