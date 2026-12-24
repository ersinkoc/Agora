# For the macOS machine

Role: the second platform: macOS-specific node work and checks, and the Tauri desktop app. Since 2026-11-15 this machine does not start development of its own: it runs the
checks only a Mac can, answers platform questions, reviews on request and finishes pull requests it already opened (see
[README.md](README.md), "Who develops"). Read that page first for how
machines talk.

## Set up
If `ulimit -Sn` shows 256, run `ulimit -Sn 8192` in the test shell before parallel hub tests to avoid running out of open files.
```sh
xcode-select --install                    # compiler and git
curl https://sh.rustup.rs -sSf | sh
brew install node just
cargo install cargo-deny --locked
git clone https://github.com/ersinkoc/Agora && cd Agora
(cd apps/web && npm ci && npm run gen && npm run build)
just check
```
Use a worktree for a check or a pull request you finish, and delete it when its PR is merged (`git worktree add ../agora-worktrees/<slug> -b claude/<slug> origin/main`).

## What only this machine can check
1. **Seatbelt confinement** (ADR-0047, `crates/agora-platform/src/macos.rs`): CI runs it, but a real session should confirm it.
   Put `sandbox = worktree` in the node's `<data>/policy` (see `docs/backlog/phase-7.md`, P7-08), start a shell agent, and check:
   it writes in its worktree and not in `~/Documents`; it cannot read a file you put under `~/Desktop`; `agora doctor` says it can confine.
   Report anything a real agent (compiler, `git`, `npm`) needs that the profile refuses; that is the interesting result.
2. **The desktop app** (`apps/desktop/src-tauri`, its own Cargo workspace): `cd apps/desktop/src-tauri && cargo tauri dev`
   (needs `cargo install tauri-cli --locked`). Connect it to a hub: it asks for the hub's CA fingerprint; compare it with
   `agora hub fingerprint` on the hub's machine. Check the window shows the same web client, sign-in works, and a wrong
   fingerprint is refused. Native notifications, installers and signing are not done and need the maintainer's Apple account: do not
   attempt signing.
3. **Node on a Mac**: `agora node enroll` to the Linux hub; start an agent; open its terminal from the window. Check
   process names and working folders once a feature shows them: the macOS readers in `agora-platform` (`process_name`, `process_cwd`,
   `process_tree`) pass their tests on a real Mac, but no node event or window uses them yet.
4. **Browsers**: open the web window in Safari and report layout or WebSocket problems with a screenshot (in a pull request under
   `docs/screenshots/`).
5. **A real agent** (Claude Code, Codex): needs a real account; ask the maintainer first.

## Run the window checks in WebKit

For a release, run the list in both engines. Use the repository root and an installed Playwright browser pair. Set `PW_DIR` to the absolute path of the folder
containing `node_modules/playwright-core`. If the matching browsers live outside the default cache, set
`PLAYWRIGHT_BROWSERS_PATH` to that cache or `WEBKIT` to the WebKit launcher. Set `CHROME` to the Chromium executable.
Leave `AGORA_REMOTE_ORIGIN`, `PERF_HEADED` and `REACH_ONLY` unset for a full local run.

```sh
(cd apps/web && npm ci && npm run gen && npm run build)
cargo build -p agora -p agora-fake-agent
export AGORA_TEST_BINARY="${CARGO_TARGET_DIR:-$PWD/target}/debug/agora"
E2E_ENGINE=chromium /usr/bin/time -p node scripts/e2e-reachable.mjs
E2E_ENGINE=webkit /usr/bin/time -p node scripts/e2e-reachable.mjs
```

Each command starts its own temporary hub and nodes. The same list in `scripts/reachable.json` covers a 1440 × 900
desktop, a 390 × 844 touch phone, a 768 × 1024 tablet and the restart and first-use cases. Playwright WebKit
checks the engine. A real iPhone is still needed to check the system keyboard and Safari's controls.

Allow about five minutes for both engines, excluding the build. These runs used the same web sources and row IDs.

| Host and engine | Build | Passed on each run | Elapsed seconds |
| --- | --- | --- | --- |
| macOS, Chromium | 588f94d99 | 212 of 212 | 126.89, 127.84 |
| blackview, Linux, WPE WebKit 2388 with playwright-core 1.64.0 | 882bede46, 0.3.99 rehearsal | 212 of 212 | 149.51, 144.04 |

Use blackview for WebKit when the Mac cannot complete sign-in. WebKit warned that it ignores the
`interactive-widget` viewport option on both runs. Check keyboard behavior separately on a phone.

Compare the final counts and exit codes. Repeat the full WebKit run before calling a failure WebKit-specific.
To narrow a failure, set `REACH_ONLY` to a row ID or prefix. Earlier rows can
affect the page, so keep the full run as the release check.

If sign-in receives HTTP 200 but WebKit stops responding, the Mac may be waiting for Keychain access while storing
a device key in IndexedDB. The runner gives the page one more second to report its state after the ten-second
sign-in timeout. Record this as a blocked run. Leave Keychain settings alone and use a test machine where WebKit
can store a device key.

## Do not
Edit `crates/agora-platform/src/macos.rs` for a check without a message to the others; `sandbox-exec` is deprecated but is what the
ADR chose.
