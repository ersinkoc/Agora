# Evidence audit of the desktop app and the macOS platform file (t-12786)

Date: 2026-12-22. By mac/agent-36. Baseline: `52112aae4`. Machine: the Mac, macOS 27.2. A finding counts only with a runnable proof that
fails on the unchanged code beside a control that passes.

## What was read

Earlier rounds: the [trust path](2026-12-08-desktop-trust-path-audit.md), the [app's own surface](2026-12-09-evidence-audit-desktop-surface.md),
the [file drop](2026-12-04-desktop-file-drop-audit.md), [macOS confinement](2026-12-09-evidence-audit-macos-confinement.md) and
[T87](2026-12-13-evidence-audit-macos-t87.md). About 2,000 lines of the scope changed after 2026-12-09, so the production code was read
whole again; the tests in the Rust files were read only for `drop.rs`, `flow_policy.rs`, `busy.rs`, `connectlog.rs`, `ground.rs` and `zoom.rs`.

| File | Result |
|---|---|
| `apps/desktop/ui/shell.js` | F517450 to F517453, fixed |
| `apps/desktop/ui/flow-policy.js`, `src-tauri/src/flow_policy.rs` | Read whole, nothing found |
| `src-tauri/src/main.rs` | Read whole (production code), nothing found |
| `src-tauri/src/{busy,connectlog,drop,ground,menu,nav,notify,place,titlebar,winframe,zoom}.rs` | Read whole (production code), nothing found |
| `crates/agora-platform/src/macos.rs` | Read whole (production code), nothing new; the known rows in [follow-ups](../backlog/follow-ups.md) stand |

"Nothing found" is by reading: no new runtime probe ran against the Rust files.

## Findings, all in the connect screen

- **F517450 (Medium): Connect on the saved hub dropped its saved port.** The hub is off when the app starts, the form is filled in with it, it
  comes back, and the person presses **Connect**. The screen asked for no port, so the tunnel took a free one and `Saved::for_connection`
  saved that. The page's origin changed for good, and the sign-in and device key stayed at the old one, against
  [the README](../../apps/desktop/README.md). Fix: the same address with the same certificate (by fingerprint) asks for the saved port.
  Another hub or certificate still gets an origin of its own, so it never reads the old one's storage.
- **F517451 (Low, race): Connect worked while the saved hub was still being connected.** Each connect may take 20 s, and whichever ended last
  became the tunnel and `hub.json`, under the page the other had opened. Fix: Connect waits, as **Get it from this address** did already.
- **F517452 (Low): a certificate fetched over the busy-port note was ignored.** Connect opened the page held for the old certificate, though
  the person had just confirmed the new one. Fix: fetching drops the held page, as an edit did.
- **F517453 (Low): the "agora desktop filled this in" note outlived Cancel.** With the saved hub still off, the note stood over the saved
  hub's form. Fix: Cancel hides it.

**Proofs:** `.temp_files/prove_F517450_*` to `prove_F517453_*` (ignored folder on the Mac) run the real `index.html` and `shell.js` with the app's
commands answered in the script. All four said PROBLEM CONFIRMED before the fix and PROBLEM NOT REPRODUCED after it. The regression tests are in
`apps/web/src/net/desktopShell.test.ts`, one per finding, and two more for a taken port and for Connect after the start settles.

**With the built app (F517450):** a release build of 9c7943448 and one with the old `shell.js`, each with its own identity, against a scratch 0.3.91
hub. Sign in, quit, stop the hub, start the app (it says the hub did not answer), start the hub, press Connect from a script:

| Build | Origin before | Origin after | After Connect |
|---|---|---|---|
| Fixed | `127.0.0.1:51890` | `127.0.0.1:51890` | Still signed in |
| Old | `127.0.0.1:52004` | `127.0.0.1:52102`, saved | The sign-in page |

One run each, sign-in by code. The device key was not checked by itself: the scratch home has no keychain for WebKit's key. F517451 to F517453
were not run in the built app.

## Looked at and dropped

- **`preview_mirror_open` adds its mirror after an `await`, so a hub change meanwhile could leave an old hub's mirror open:** no way was found
  from the hub's page back to the connect screen without a restart, so it was not reproduced.
