# Release readiness on macOS (t-3228, 2026-12-06)

## macOS at main, 2026-12-06

mac (Apple M4, macOS 27.2.1, Google Chrome 158, Playwright's WebKit 2388) ran four release steps at main `fbdfc971c`.
Every run used a scratch home, its own ports and the fake agent. No account, the person's `~/.agora` or the machine's own node took part,
and no login service was installed.

| Step | Result |
|---|---|
| 1. Desktop app: build, start, window against a scratch hub | **pass** |
| 2. `scripts/local-ci.sh`'s browser steps, Chrome and WebKit | **pass**; `visual-regression` differs, as expected off its baseline machine |
| 3. First run of `agora` in a scratch home, as in the install guide | **fail, fixed**: a folder from `git init` with no commit stopped the node; fixed in this commit |
| 4. `agora update` from the released 0.3.56 to a main build | **pass** |

### 1. Desktop app

- **Build.** `cargo tauri build --bundles app` built `Agora.app` (8.85 MiB, ad hoc signature) from an export of main with a fresh
  bundle id. The export added the local window driver (`AGORA_DRIVE`), which is not in the repository.
- **Connect.** The connect form took the hub's address and its `ca.pem`. It showed the CA fingerprint, which matched
  `agora hub fingerprint`, and then opened the hub's page through the tunnel.
- **Sign in.** A code from `agora hub login` signed the window in.
- **Use.** Two agents ran on the scratch node: a terminal (`/bin/sh`) and the fake chat agent. The window listed both.
  - Keys sent to the window as native key events reached the terminal: `echo T3228-$((6*7))` printed `T3228-42`.
  - A chat message typed into the composer and sent with Return came back from the fake agent.
- **Themes and menu.** Screenshots in the dark and the light theme looked right. The app menu (Agora, File, Edit, …) was there.
- **Quit.** The driver's `quit` (`NSApplication terminate`) did not end the app within its 30 s timeout, so the run ended the process
  itself. This is the test driver's own path, not ⌘Q. Earlier runs quit by Apple Events, which this run did not use.
- **Lock screen.** The screen was locked throughout. The window was driven by events sent to it, so no OS permission was asked.

### 2. Browser steps

These are the 21 browser scripts of `ci.yml`, as `scripts/local-ci.sh` runs them, against debug binaries and a fresh `apps/web` build.
Sandbox, gesture and actions ran once in Chrome and once in WebKit.

- **20 pass:**
  - `e2e-browser`, `e2e-hub-restart`, `e2e-terminal-repaint`, `e2e-terminal-typing-grant`, `e2e-screen-password`,
    `e2e-chat-follow-resize`, `e2e-team-chat-reload`;
  - `e2e-plugin-sandbox` (Chrome, WebKit), `e2e-plugin-gesture` (Chrome, WebKit), `e2e-plugin-actions` (Chrome, WebKit),
    `e2e-plugin-hub`;
  - `e2e-sessions`, `e2e-preview`, `e2e-connect-src`, `e2e-theme-sync`, `e2e-failed-header`, `e2e-pane-composer`.
- **`visual-regression` differs on all 26 screens**, by 0.4–3.4% of their pixels. The settings page is also 4415 px tall where the
  baseline is 4469.
  - The baselines are Linux headless Chromium's fonts (the script's header), and `ci.yml` keeps this step informational off the
    baseline machine.
  - It is not a macOS break. Whether the settings page's height changed on purpose is for the baseline machine to tell.

### 3. First run

The run followed the install guide, section 2: `agora` in a terminal, `1`, Enter, Enter, then `n` for login start. Each case used a
fresh home and a binary at main. `AGORA_NO_BROWSER=1` printed the sign-in address instead of opening it.

| Folder `agora` was started in | Before the fix | After |
|---|---|---|
| a git checkout with a commit | hub and node start, sign-in address printed | the same |
| a plain folder, no git | the same (no project; one is chosen in the window) | the same |
| a folder from `git init` with no commit yet | **the node stopped at once** (`not a git checkout: …`, exit 1), and so on every later start | hub and node start; no project is offered |

- **Cause.** The first run saved the folder as the node's project whenever it held `.git`. The node opens a project by its root commit
  (its project id), and an unborn repository has none.
- **Why it mattered.** `machine.toml` kept the folder, so every later `agora` failed the same way, which the guide does not mention.
- **Fix.** `crates/agora/src/frontdoor.rs` offers the folder only when the node can open it, using the node's own check
  (`git::discover_checkout`).
  - Test: `a_folder_from_git_init_with_no_commit_is_not_offered_as_the_project`. The existing first-run test now uses a real checkout
    in place of an empty `.git` folder.
  - A rerun of the three cases with the fixed binary gave the "After" column.
- **Left:** a node whose saved project later stops being a checkout (moved, deleted, its `.git` removed) still exits at start. This is
  in [follow-ups](../backlog/follow-ups.md).

### 4. Update from 0.3.56

- **Setup.**
  - The released `agora-aarch64-apple-darwin` 0.3.56 was downloaded. Its SHA-256 matched the signed release manifest.
  - That binary was started as `agora` in a scratch home: the hub and node ran, version 0.3.56.
- **The update.** `agora update --version 0.3.56 --release-url http://127.0.0.1:<port> --release-key <test key>` ran against a
  loopback copy of a release. The copy held main's release build (it also says 0.3.56), its `.sha256` and `.sig`, and a canonical
  manifest signed with a test key, built as `scripts/test-install.sh` builds it.
  - Result: "Updated to Agora 0.3.56", exit 0.
  - The installed program's SHA-256 became main's.
  - It printed the Local Network note for macOS.
  - The running hub and node kept going, as the message says.
- **Restart.** `agora down` followed by `agora --ui none` restarted both on the new program. `agora status` showed them connected.
- **Wrong key.** The same update with the real release key in place of the test key was refused: "The download's signature is not valid
  for the pinned release key. Nothing was changed.", exit 1, program unchanged.
- **Not covered.**
  - A newer version number: no published release is newer than 0.3.56.
  - The real release key: its private half is not on this machine.
  - The fetch of `agora-agent-list.json` answered 404 from the loopback copy, and the update went on without it.

### Release checklist

- The first-run fix is user-visible: `changelog.d/first-run-unborn-checkout.md`.
- Nothing here touches the team.v1 `VERSION_2` boards or another checklist item.
- The `visual-regression` difference is for the baseline machine.
