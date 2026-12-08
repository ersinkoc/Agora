# Desktop trust path: evidence audit, round 1

Date: 2026-12-08. By gmktec/agent-28 for agent-191. Code: `main` at 7f4187bea.

## Scope and contracts
- **Scope:**
  - `apps/desktop/src-tauri/src/main.rs`: `asked_from`, the `asked`, `saved`, `connect` and `forget` commands, and `hub.json`.
  - `apps/desktop/src-tauri/src/busy.rs`.
  - `apps/desktop/ui/shell.js`.
  - `crates/agora/src/frontdoor.rs`: `open_desktop`, `desktop_hub` and `desktop_args`.
- **Read beside it:**
  - `crates/agora-desktop-tunnel`: `the_ca`, `fingerprint`, `connector`;
  - the app's `capabilities/` and `build.rs`;
  - `panelcmd::hub_host_port` and `hubcli::local_dial_addr`.
- **Contracts:**
  - [ADR-0048](../adr/0048-desktop-app-is-a-thin-tauri-shell.md), decisions 2 and 3 and Amendment F decision 1;
  - [threat model](../security/threat-model.md) T44 and the desktop rows T22, T55, T69, T114 and T126;
  - the doc comments of `Asked`, `asked_from`, `connect` and `desktop_hub`;
  - shell.js's own comments and `apps/web/src/net/desktopShell.test.ts`.

**Method:** a finding counts only if a runnable proof fails on the current code against a nearby control that passes, and its fix
passes a verifier with edge cases. The proofs and the ledger stay in the ignored `.temp_files/`
(`ledger_desktop-trust-path.md`, `prove_F2041_*`, `verify_F2041_*`).

## What holds
- **Only three commands for the hub's page:** it reaches only its three commands. `asked`, `saved`, `connect` and `forget` are the
  local screen's alone (`capabilities/default.json` is `local: true`). The Tauri mock-runtime test
  `only_the_notification_browser_and_zoom_commands_are_open_to_the_hub_page` pins it, `asked` included.
- **One CA, as confirmed:** the fingerprint the person confirms names the one CA the tunnel trusts. `the_ca` refuses text holding a
  second, different certificate, and `connector` roots exactly that one.
- **Nothing connects by itself:**
  - `connect` runs only from Connect (or Enter in a field), and with the saved hub's own values at start.
  - What `agora desktop` asked for never replaces a saved hub without Connect. `desktopShell.test.ts` pins both.
- **No secret on the command line:** `agora desktop` passes only the hub's address and the CA file's path, never a sign-in code (a
  program's arguments are readable by every user). It prints the fingerprint the app will show.
- **`busy.rs`:** zero or one tries still make one attempt, and only WebView2's "in use" error (0x800700AA) is tried again.

## Finding, fixed (waits for review)
**F2041 (Low): the connect screen did not name the asked hub as given.**
- **Where:** the saved hub's failure path in `shell.js` put the asked hub into its note and its "Use X instead" button with
  `String.replace('{hub}', a.hub)`.
- **Cause:** a replacement string reads `$'`, `` $` ``, `$&` and `$$` as patterns, and `asked_from` accepts any non-whitespace text
  of up to 255 bytes. So a hub such as `new$'hub$`x$&:7444` showed pieces of the template instead of itself. The control
  (`new-hub:7444`) was exact.
- **Impact:** display only. rustls refuses `$` in a server name, so such a hub can never be dialled, and the field the button fills
  holds it verbatim.
- **Fix:** both calls take a function (`() => a.hub`), whose result is never read as a pattern.
- **Proof:**
  - It was red before, and FIX VERIFIED three times after, with edge cases `a$$b$1:7444`, a hub that is only `$&`, and `[::1]:7444`.
  - Regression test: `desktopShell.test.ts`, "names the asked hub exactly as it was given". It was red first and is green after.

## Looked at and dropped
- **`desktop_hub` dials `localhost:<port>` for a hub bound to one specific address:** a documented choice, not a defect. Setup only
  writes 0.0.0.0 or 127.0.0.1, `agora web` opens `https://localhost:<port>` the same way, and `desktop_hub`'s doc says
  `localhost`.
- **The saved hub is untrusted while `agora desktop` asks for the same address with a new CA, and no "Use … instead" is offered:**
  `desktopShell.test.ts` pins this on purpose ("says nothing more when the asked hub is the saved one", with a different CA). It
  is the common case after a local hub's CA changes, because every local hub is `localhost:<port>`. Then the person has to paste
  `ca.pem` by hand. **A question for agent-191:** should "another hub" mean another address *or* another CA?

## Not reproduced (observation only)
- **F2042: the asked CA file's size bound.** `asked_from` checks `metadata().len()` against 64 KiB, then reads the file with no
  bound.
  - A file that reports 0 bytes but holds more (`/proc/kallsyms`, about 18 MB on gmktec) would be read whole before `fingerprint`
    refuses it. `Asked`'s doc says "a regular file of at most 64 KiB".
  - It is not proven: that needs the desktop crate built and run. It is also not a trust issue, since the path comes from the app's
    own command line.
  - A bounded read (`take(ASKED_CA_MAX + 1)`) would close it if wanted.

## Validation
- **Run:**
  - the focused proof and verifier (see above);
  - `npx vitest run src/net/desktopShell.test.ts` three times: 4 passed;
  - `npm run -s typecheck` and `node --check apps/desktop/ui/shell.js`: ok;
  - `git diff --check`: clean.
- **Not run:**
  - the desktop crate's cargo tests, because no Rust changed;
  - a linter, because none is configured for these files.

## Next round, if wanted
The tunnel's `PinnedVerifier` and `server_name` (its IP-name fallback), where the one-CA rule meets the name check.
