# Evidence audit of the desktop app's own surface on macOS (t-4696)

Date: 2026-12-09. Baseline: `50bd7b009` (`apps/desktop/src-tauri`, `crates/agora-desktop-tunnel`). Roadmap: M1.5, review debt.
Machine: the Mac, macOS 27.2, Tauri 2.12.7, wry 0.57.2.

## Scope and method

The question was what a page shown in the desktop app can reach beyond the hub's page itself:
- the Tauri commands, from the hub's page and from plugin frames;
- the connect log;
- deep links;
- the tunnel;
- whether the webview can be sent off the hub's origin.

Method:
- The code was read first: `nav.rs` (`decide`, `place`), the command guards (`webview.label() == "main"` and `on_hub_page`), the two
  capabilities (`default.json` for the app's own screen, `hub-page.json` for `http://127.0.0.1:*`), `connectlog.rs`, and the tunnel's
  `addressed_to_tunnel`.
- Runtime probes ran in a kit build of the app under its own bundle id (`dev.agora.desktop.t4696a`, then `t4696b` with the fix), so it
  never saw the person's saved hub. It was connected to a disposable hub on `127.0.0.1:17969` with its own home. An `open` on its `PATH`
  only logged, so no address reached a real browser.
- Scripts ran in the page through the kit's eval driver (WebKit's `evaluateJavaScript`). No clicks or keys were sent.
- A decoy server on `127.0.0.1:18001` logged any request that reached it.
- The evidence files are in the ignored `.temp_files/` folder on the Mac: the ledger `ledger_apps-desktop-src-tauri.md`, plus
  `prove_F1803_*` and `verify_F1803_*`.

| Area | Result |
| --- | --- |
| Commands from the hub's page | `page_zoom` works (control: `innerWidth` 1200 → 1090 and back). |
| Commands from a plugin frame | Refused. The real frame page (`/plugin-frame.html`, `sandbox="allow-scripts"`) running probe code as a plugin's entry: no `__TAURI__` or `__TAURI_INTERNALS__`; a raw post to the IPC handler changes nothing; `fetch('ipc://…')` fails. Its `window.open` returns `null`, and setting `top.location` throws `SecurityError`. |
| Another loopback port | Unreachable. A frame at `http://127.0.0.1:18001` never loads (the hub's `frame-src 'self'`, and the decoy saw no request). Setting the top window's `location` there leaves the page where it was (`Nav::Drop`). |
| New windows | **Reach the browser with no click: F1803, fixed.** |
| Deep links | None registered: no URL scheme and no document type in `tauri.conf.json` or the bundle's `Info.plist`. |
| Connect log | `clean` drops userinfo, query and fragment (where a sign-in code travels), control characters and whitespace, and caps the line at 200 characters. The file is opened `0600`. |
| Tunnel | One `Host`, the exact port, the name `127.0.0.1` or `localhost`; `Origin` exact or absent (`null` refused); a bare LF refused; head capped at 16 KiB (the crate's 18 tests). |
| The app's own screen | Reads no URL parameter. |

## F1803. A page opens any number of addresses in the person's browser, with no click

**What happens.** `nav.rs` said a new window "needs the person's click", so it saw no need to limit new windows. WebKit on macOS does
not ask for one: a page's script calls `window.open(url, '_blank')`, and `on_new_window` sends every http(s) address to the browser
(`Nav::Open`, which still answers `Deny` for the webview).

A hub page carrying hostile script could open tabs in a loop, each one a page of the attacker's choosing. `open_hub_in_browser` was
already spaced (`BROWSER_GAP`, 2 s); this path was not.

Severity: low. Each address still opens in the person's own browser, never in the app, and is never followed in the webview. Within the
app, nothing more is reachable than before.

**Proof and controls.** `prove_F1803_page_opens_browser_without_click.py`, against the unmodified build:

```
control 1, one window.open reaches the opener: True (1)
control 2, a javascript: address never does: True (0)
EXPECTED: a burst of 5 window.open with no click reaches the browser at most once
ACTUAL:   5 reached it
PROBLEM CONFIRMED
```

**Fix.** `main.rs` `new_window_opens`: an `Open` decision goes to the browser only if `PAGE_OPENS` allows it. That is a `Spaced`
limiter, the same as the browser and zoom ones, with a 1 s gap. A dropped address takes no turn. A unit test
(`a_pages_new_windows_reach_the_browser_spaced`) failed before the fix (`0 ms after`) and passes after it. `nav.rs`'s module comment no
longer says a click is needed.

**After the fix.** With the same proof unchanged, three runs gave `ACTUAL: 1 reached it`, then `PROBLEM NOT REPRODUCED`. The verifier
passed three times in a row (`FIX VERIFIED`). It checks:
- the page is on the tunnel;
- a burst opens once;
- a second burst after the gap opens once more;
- a `javascript:` address takes no turn;
- opens 1.2 s apart all open.

## Observations (not findings)

- **Plugin frames are held off by one guard, not two** (defence in depth).
  - Tauri checks a call against the capabilities by the URL of the frame that sent it: wry hands over `frameInfo.request.URL`, and
    Tauri's `webview/mod.rs` uses it as `acl_origin`.
  - For a plugin frame that URL is `http://127.0.0.1:<tunnel>/plugin-frame.html`, which matches `hub-page.json`'s
    `http://127.0.0.1:*`.
  - The command guards check the top window's address, and the top window is the hub's page.
  - So a frame is kept out only because it lacks Tauri's invoke key. Tauri injects that key into the main frame only (probe: no
    `__TAURI_INTERNALS__` in the frame).
  - `hub-page.json`'s own description, "A plugin's frame is an opaque origin and cannot reach it", rests on that key, not on the frame's
    origin.
  - Nothing reached a command in this round.
- **Narrowing the capability: possible, but only by path.**
  - A capability can be built at runtime. `titlebar::grant(port)` already adds one, for `http://127.0.0.1:{port}`, through
    `CapabilityBuilder`.
  - The exact hub origin alone would not shut out a plugin frame, because `/plugin-frame.html` is served from that same origin.
  - The path cannot be spelled as plain `/` either: Tauri's `RemoteUrlPattern` (tauri-utils 2.10.4, `acl/mod.rs`) widens an empty or
    `/` pathname to `*`, and the same happens to `{/}`.
  - `http://127.0.0.1:{port}/{index.html}?` keeps its pathname. In URLPattern (Node, the same spec as the `urlpattern` crate) it matches
    `/` and `/?a=1#code=x`, and refuses `/plugin-frame.html` and another port.
  - The window only ever rewrites its hash (`App.tsx`, `net/session.ts` keep `pathname`).
  - Done in t-4727: F1804 below.

## F1804. A plugin frame that holds the invoke key reaches the hub page's commands (t-4727)

**What happens.** This is the first observation above, proven.
- The proof captures the hub page's own `page_zoom` message, key included. `window.ipc` is frozen, so it wraps the `JSON.stringify`
  that Tauri's ipc script serialises the message with.
- The real plugin frame posts that exact string, and the hub page zooms.
- Severity: low, because the frame must first get the key, which Tauri never gives it. The capability alone did not keep the frame out.

`prove_F1804_plugin_frame_with_key_reaches_command.py`, on the t-4696 build, three runs:

```
control 1, the captured message from the main page zooms it: True
control 2, the frame with a wrong key changes nothing: True
EXPECTED: the plugin frame posting the keyed message leaves innerWidth at 1200
ACTUAL:   innerWidth 1090
PROBLEM CONFIRMED
```

**Fix.** `capabilities/hub-page.json` (`http://127.0.0.1:*`) is gone.
- When a tunnel opens, the shell adds `hub_page_grant(port)` for that tunnel's page only: `nav::page_pattern`,
  `http://127.0.0.1:{port}/{index.html}?`, with any query and fragment.
- The titlebar and winframe window grants use the same pattern.
- The mock-app test now refuses `/plugin-frame.html` and another port. It was red first, with `http://127.0.0.1:4100/plugin-frame.html
  reached the command`.
- The pattern test lists what must and must not match, as Tauri's `RemoteUrlPattern` reads it.

**After the fix.** The same proof gave `ACTUAL: innerWidth 1200`, then `PROBLEM NOT REPRODUCED`, three times, with both controls
passing. `verify_F1804_*` passed three times in a row (`FIX VERIFIED`). It checks each grant from the main page (it acts) and from the
frame holding the key (refused):
- `page_zoom`;
- `open_hub_in_browser` (a line in the logging `open`, or none);
- the titlebar's `internal_toggle_maximize` (the window's frame).

The F1803 verifier still passes on this build.


- `cargo test` in `apps/desktop/src-tauri`: 75 passed (74 before, plus the new test).
- `cargo clippy --all-targets -- -D warnings`: clean.
- `cargo fmt --check`: clean.
- Kit build `cargo tauri build --bundles app`: OK.
- Windows (WHITE, x86_64-pc-windows-msvc, the patch on `5a1a2c2bb`): `cargo build` finished with no warnings; `cargo test` 75 passed.
- Linux build: not run (no cfg-gated code was added; blackview has no desktop toolchain).
- t-4727: `cargo test` in `apps/desktop/src-tauri`, 75 passed (the command and grant tests changed in place, none added). `cargo clippy
  --all-targets -- -D warnings` and `cargo fmt --check` are clean. The kit build is `dev.agora.desktop.t4727a`. Linux (gmktec, Ubuntu, webkit2gtk-4.1
  2.52.6, both patches on `e820eecdb`): `cargo build` with no warnings, `cargo test` 75 passed, clippy clean. Windows: a by-hand
  `desktop.yml` run after the push.
