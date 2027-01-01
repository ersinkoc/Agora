# Testing strategy

- **Unit:** `agora-core` pure logic; manifest rule engine against fixture screens.
- **Protocol:** golden fixtures per message (binary + JSON), compatibility tests between generations.
- **Fake agent:** `agora-fake-agent` simulates screens (L1), ACP (L2), and the adapter protocol (L3) from a
  script, so integration tests never need real agents, accounts, or tokens. A test process runs its own copy of it
  (`crates/agora-fake-agent/support/mod.rs`, included by every test that starts one): it builds the binary under a lock file and
  copies it to `target/<profile>/fake-agent/<pid>/`, because on macOS every `cargo build` removes and copies the shared binary again
  (cargo#10060), and a test process that started an agent from that path while another one built got a missing or partial file.
- **Target folder outside `/tmp`:** on Linux every confined agent may write `/tmp`, and the node refuses a grant that reaches one of
  its protected paths. The tests that start a confined agent keep the node's folders under `CARGO_TARGET_TMPDIR`, so with
  `CARGO_TARGET_DIR` (or the checkout) under `/tmp` they fail with `protected_path_reachable`, `control_token_reachable` or
  `agent.sandbox_unavailable`. Put an export's target folder elsewhere (e.g. under `~/.cache`);
  `crates/agora-node/tests/target_outside_tmp.rs` fails first and says so.
  `scripts/check-test-agent-probes.sh` also puts its private HOME under `~/.cache` by default, outside `/tmp` and `/var/tmp`; set `AGORA_TEST_PROBE_BASE` to another short path outside those trees if needed.
- **No installed tool in a test node:** a node asks its host kinds' programs for their version when it starts, so a test that starts one
  calls `fake_agent_bin::hide_installed_host` (or `guarded_manifests`) first. `scripts/check-test-agent-probes.sh --text`, which
  `scripts/check-docs.sh` runs, names a test file that starts a node without it. The bench has its own `hide_installed_host`.
- **Integration:** in-process hub + multiple nodes + fake agents; scenarios: disconnect/replay, handoff,
  leases, approvals with signatures, update with live handoff.
- **Web tests:** run `npm run gen` in `apps/web` before `npm test` or typecheck; the ignored `src/gen` files can
  be stale and cause a misleading Vitest failure.
- **Platform:** CI matrix Linux, macOS, Windows; PTY/ConPTY conformance tests in `agora-platform`.
- **Performance:** benchmarks for PTY → VT → detection → fanout with 1 and 20+ terminals and several clients;
  regressions fail CI above a threshold.
- **Real-agent smoke tests:** manual or nightly, opt-in, with dedicated accounts.

## Browser checks of what a person does to an agent

Each script starts a throw-away hub and node with `agora-fake-agent` only (`scripts/browser-harness.mjs`), except those marked
"fixture", which use the web app's own Vite server and fake data. The node and its agents get a scratch user home too (HOME, and
USERPROFILE, HOMEDRIVE and HOMEPATH on Windows: `scripts/scratch-home.mjs`), never the person's, whose `~/.claude` a Windows run once
showed in its screenshots (t-10891); `startStack` checks it at start, and `scripts/check-scratch-home.mjs` (ci.yml's rust job, all three
systems) proves the helper does. The browser harness opens the shell on Agents (`scripts/e2e-frame.mjs`). A full release run of `ci.yml` has 14 jobs with the operating-system matrices expanded.
The `web` and `web-cross-browser` jobs run the scripts marked CI (CI runs by hand), and `scripts/local-ci.sh` reads
that list from ci.yml. The separate `web-e2e` job runs every other script that passes on main (t-12169: three
board scripts had gone red unseen while no step ran them, t-12166). A script no workflow runs is named in `scripts/e2e-outside-ci.txt`
with why (a helper module, a drill that needs a second build, or a failure on main with its card); `scripts/check-e2e-listed.sh`, which
`scripts/check-docs.sh` runs, fails on a script that is neither. Those are run by hand when their area changes. A drill that starts
nodes itself gives its own process a scratch home first, so the copies of its environment never carry the person's. "WebKit" in the CI column: ci.yml runs it again
in WebKit (`E2E_ENGINE=webkit`, the desktop app's engine on macOS) (t-4513): 2.9 minutes of the job for these steps, 5.2 for all of its WebKit steps (run 48171450921).

A dead network process (t-12441, t-12803, t-12840): Chromium does its networking in a process of its own, and when that dies every
request ends in `net::ERR_ABORTED` as if the page were broken. `scripts/e2e-network.mjs` compares its id. The scripts that load most
(`e2e-card-fit`, `e2e-card-editor`, `e2e-board-fit`, `e2e-office-fit`, `e2e-phone-frame`, `screenshots-sidebar-groups`) do a failed step
again only when the process died in that step or the one before it, at most five times in a run. `e2e-plugin-hub` changes its hub as it
goes, so only a load of the window is done again. Every other failure stands the first time, and WebKit, which tells no such id, never
repeats anything. Any script whose browser `browser-harness.mjs` or `e2e-engine.mjs` starts prints a `note:` at the end when the process
died during its run: look there before looking for a fault in the page.
After such a death an open window does not reconnect in every setup (t-12839; macOS, Chrome 159.0.8154, headless, 2026-12-22). With the
certificate exception these scripts use, each new WebSocket ended in "opening handshake was canceled" for the 25 s watched, while `fetch`
worked; loading any page heals it. Over plain `http://localhost` the same signed-in window was back by itself within 0.5 s, 6 of 6, so
the exception belongs to it. On Linux with Chromium 156 it came back with the exception too. Not tried: a certificate the browser
trusts, a hidden window, a headed one. If the socket stays down after a certificate exception, reload the window.

Two older timeouts (t-15178, tree `0279fdd0f4d6`) did not recur in three Linux Chromium runs each.

- `e2e-preview-notice` now opens Preview through More. The one timeout was in the old test that seeded a layout and
  reloaded it. Keep the node log with `AGORA_E2E_LOGS` if a suggestion goes missing. The first wait is 45 seconds.
- `e2e-team-chat-reload` found both agents and showed the message once after each of two reloads in every run.
  If the relay socket is missing again, capture the fake agent's stderr and node log before changing the 15-second wait.

A tab reloaded many times (t-13114): the documents of the loads before stay until Chromium's first big clean-up. `e2e-card-fit` reloaded one
tab 39 times and kept 113 documents and 360 MB, and that clean-up came during the last design: it cut the load under way, which then never
ended, or crashed the tab. It turned three CI runs red (50873374283, 50942254515, 50985755283), was repeated on 4 cores (3 of 3 in forced
colours) and is gone with a new tab every ten designs (3 of 3 clean). After a forced clean-up the window holds 4 documents, so it is no leak
of ours. A script that loads the window dozens of times opens a new tab now and then. As a second guard `e2e-card-fit` gives
`e2e-network.mjs` its page (`silent`): a page that does not even answer `1`, while the server does, is opened anew once in a run with a
`note:`; a page that answers is judged by what it shows, the first time.

An action that times out (t-14235): when a click, a fill or another action has waited five seconds or more in vain, `browser-harness.mjs`
prints one line before the error: whether the page still answers, whether it draws a frame, the machine's load, and where it kept a picture.
"does not answer" is a page kept busy, a fault to look for in the window, or a browser that hangs; "answers but draws no frame" points at
the browser or the machine.
Nothing runs in the page before that, so no measurement changes.

Accessibility (t-10983): scripts that show a view call `checkA11y` (browser-harness.mjs), which runs axe-core over that view in the dark
and the light theme and fails on any WCAG 2.2 A or AA violation; what axe cannot decide (a colour behind an overlay, say) is printed as
`note axe` for a person to look at. It reads axe-core from PW_DIR beside playwright-core, says SKIP where it is missing, and fails there
under `AGORA_E2E_AXE=1`, which the browser jobs in ci.yml set. axe does not judge focus or announcements, so the scripts check those themselves:
where the focus goes when the control that had it goes (Accept several, the restart dialog, the preview line), that Tab stays inside a
dialog over another, and the More dot's 3:1 contrast. Checked so far: Accept several, the Everyone room, the restart dialog, the
machine-away views, the card design editor, task numbers (Board, details, Team chat) and the preview line with More and its card.

| Action | Script | Frame | CI |
| --- | --- | --- | --- |
| A pane's head card: Restart (asks, stops, opens Start with the kind chosen) and Stop (asks, closes) | `e2e-live-controls` | shell | yes, and WebKit |
| A pane's ⋯ Restart… (an agent in the project folder and one in its own working copy) | `e2e-restart-agent` | shell only | yes |
| Settings scopes, search, old bookmarks, theme and plugin catalogs and activity | `e2e-settings-scope` | shell and phone | yes |
| Lock (the agents keep running; a reload stays signed out) | `e2e-live-controls` | shell | yes, and WebKit |
| Board's Add task on a shared board | `e2e-live-controls` | shell | yes, and WebKit |
| Moving a pane by pointer (Chromium and WebKit) | `e2e-pane-move` | default | yes |
| Map, the theme editor and every place's subject as panes (a tab, a split, Tools ▾, +, the palette, after a reload) | `e2e-place-panes` | shell | yes |
| A chat's message box in a crowded window | `e2e-pane-composer` | default | yes, and WebKit |
| The Agents list, tabs and file rows without a bar on one side, in a narrow pane and on a touch screen | `e2e-explorer-no-bars` (built demo) | shell | WebKit only |
| A narrow pane's warnings ("runs without asking", "asks less", "confined") and its **+N** at 476 and 390 px | `e2e-pane-warnings` (demo) | shell | no |
| A pane's tabs with whole names, or behind **+N**, from 1100 to 1920 px | `e2e-tab-names` (demo) | shell | yes, and WebKit |
| Nothing crosses a tab's frame: pane tabs with every mark at 1440, 1024 and 390 px and in narrow panes, and the window's other tab rows | `e2e-tab-frame` | shell | yes, and WebKit |
| The Agents list at 220, 288 and 480 px, 100 and 125 %: a project's name whole or at its floor, its counts and + ⋯ in its head, each agent once, line two one fact, and a second pass in Turkish (t-4238; an empty context box counted as a second until t-6626) | `e2e-agents-list-fit` (fixture) | shell | yes |
| Every agent card design at 320 px, English and Turkish, and in forced colours: in the phone's Agents list and the design editor's previews no fact leaves its card, no vertical label or state, permission or confinement word is cut, a context bar's fill shows (t-10761) | `e2e-card-fit` (demo) | phone | yes |
| The agent card editor: the row menu, Appearance, moving lines, undo and redo per design, export, backup and import, state layouts, agent and project overrides, two tabs, the phone gallery in both themes (t-10920) | `e2e-card-editor` (demo) | default and phone | yes |
| An agent whose machine is away (t-10753): "Machine away" in its head, the prompt box's waiting line without the chat's invitation, "Shown when <machine> is back" in Terminal and Conversation, and each view back by itself once the machine runs again (Linux and macOS: the node is frozen with SIGSTOP) | `e2e-machine-away` | default | yes |
| Links that go silent without ending (ADR-0070): a frozen machine shows offline within the hub's deadline and is back by itself, a frozen hub is noticed ("Cannot reach your Agora") and the window and machine come back, and so after a killed hub is started again on the same data; the agent keeps running throughout (Linux and macOS for the freezes) | `e2e-link-silent` | default | yes |
| A host-mode agent (WrongStack's way, ADR-0190 Amendment A; here agora-fake-agent as the host): the provider, model and effort it reports reach its row in the Agents list ("opus · high", the provider in its title), and follow a change it makes in its own screen without a reload | `e2e-host-values` | default | yes |
| The manual (t-10730): About and updates' Manual row and the palette's **Open the manual** both open the release page of the hub's version, or the newest release's for a development build (the page itself is answered locally) | `e2e-manual` | default | yes |
| Nothing is lost (t-11613, the maintainer, 2026-12-19): every place, project tab, Machines tab, Settings section, right sidebar subject, sidebar key, the palette, the top bar's More and Tools menus and every phone screen named in `scripts/reachable.json` opens, at 1440 wide and as a phone, with no page error. A UI slice runs it before its push and adds a row for what it adds; a row leaves the list only with the maintainer's OK (`REACH_ONLY=<id prefix>` runs some). It runs the same in WebKit (`E2E_ENGINE=webkit`): the phone part is a window of its own with Playwright's `hasTouch`, not a Chromium-only call | `e2e-reachable` | default | yes |
| An agent's plan on Home's Working card (t-12306): a chat agent reports a plan of five steps, its card says "2 of 5" and then "3 of 5" with the line at that share, inside the card, and the line goes when the turn ends | `e2e-home-plan` | default | yes |
| The right sidebar's old tabs, now places (t-10620; S4, S5b): Team chat's list shows twelve messages (not the last five), newest first, beside its box; the Projects place's rows have the Agents list's own ⋯ items, a removal leaves at once with Undo or asks where agents run, and a removed project stays out after a reload | `e2e-side-tabs` | default | yes |
| A machine notices an agent's web server by itself (ADR-0088 Amendment B, t-10930): More ⋯ carries a dot and its Preview row says **New suggestion** until the pane shows the card "<agent> started a server on port N", which opens only when Open is pressed and is dismissed; another program's server is never suggested (Linux and macOS) | `e2e-preview-notice` | default | yes |
| Images to an agent's terminal (ADR-0199 step 1, t-11708): a PNG pasted on the pane of a kind whose `[paste]` says `path` is sent to its machine and its quoted path typed (the file holds the same bytes), the pane says **Image sent to laptop**, a drop goes the same way, a file that is no image by its bytes is refused in words with nothing typed, a text paste is as before, and a Shell takes no image even when its manifest says `path`. On local Linux a space in the temporary directory forces quoting. The fake reads the path and the following text on one line. The test checks the private folder (0700), file (0600), the 32 MiB limit and cleanup on exit. The ACP fake checks the GIF block byte for byte | `e2e-image-paste` | default | yes |
| Task numbers (t-10886) on a machine's own board, whose numbers run to 16 digits: a card's number copies on click and opens nothing, the Board filter finds a task by its digits, the palette's **Open t-N** opens Board with its details from another place, and Team chat links a number standing as a word (never in `t-N.md` or `src/t-N`) to the same details | `e2e-task-numbers` | default | yes |
| The left list's groups as cards with a title band (four groupings, 220 to 390 px) | `screenshots-sidebar-groups` | shell | yes, and WebKit |
| The grid, a divider, maximize, a pane as a tab, a saved layout | `e2e-layout` | default | no |
| Typing into a terminal under signed input (the terminal's own replies never ask) | `e2e-terminal-typing-grant` | default | yes |
| Handing a task on at its holder's checkpoint, on a machine's board and on the shared board | `e2e-task-handon`, `e2e-task-handon-shared` | default | yes |
| A project's team (ADR-0155): roles, leader, give and review on one machine's board and on the hub's board of two machines, the window's Team tab and its changes reaching the machine; a machine board that holds the team alone is the project's one board (t-6238) | `e2e-team` | default | yes |
| A flow on a machine's own board, set up and stopped from the window: it gives, checks and reviews with fake agents; a card's Stop for one task ends that task's run only (ADR-0169, t-6653) | `e2e-flow` | default | yes |
| A shared project's flow, which the hub runs across two machines: set up and stopped from the window (ADR-0169 Amendment A) | `e2e-flow-shared` | default | yes |
| A flow on a shared project both machines met only by a start from the window, also after the hub and a machine started again | `e2e-flow-met` | by hand | yes |
| Two flows in force on one shared board, each taking its own label's cards; the overlap said before signing, one stopped alone (ADR-0169 Amendment D) | `e2e-flow-many` | default | yes |
| A machine's clean-up offers a chosen folder's build output: in use while an agent works there, unticked once it stopped; ticked, only `target/` goes (ADR-0064 Amendment B) | `e2e-workspace-folders` | default | yes |
| The owner moves and adds cards on a machine's own board from the window (ADR-0163) | `e2e-machine-board-edit` | default | yes |
| Writing in Team chat (each agent gets it as a person's message) | `e2e-team-chat-post` | shell | WebKit only |
| Team chat's composer in a room: a typed draft keeps its room when another is chosen, and only that room's agents get it | `e2e-live-controls` | shell | yes, and WebKit |
| Team chat after a reload | `e2e-team-chat-reload` | default | yes |
| Agora was updated, by keyboard alone from a terminal: Tab stays in it, Esc out of the palette gives it back, the palette's Go to the notice reaches Reload, Tab Close, Enter reloads (desktop and phone, en and tr); the same for the notice of a newer version, alone and with both there | `e2e-update-notice-keys` | default | yes |
| A new person's first window (nothing stored but the sign-in): the sign-in screen from the entry alone with the window's chunk fetched after its first paint (desktop and phone), then the shell on Home, also after a reload, with no sign-in screen | `e2e-first-load` | none chosen | yes |
| Allow on a request, signed by the browser | `e2e-browser` | default | yes |
| Allow once, Allow always and Deny, and the Activity page that records them | `e2e-audit-approval-decisions` | default | no |
| A request answered in its row, never on cut text | `e2e-fleet-rows` (fixture) | default | no |
| The request cards' shared slot: Later, a failed answer, the count of others | `e2e-request-cards` (fixture) | default | no |
| Allow on a phone, in reach, at phone and tablet sizes | `e2e-phone` | phone | no |
| A phone's Home: the first request with Allow on the first screen, at three sizes | `e2e-phone-frame` (fixture) | phone | WebKit only |
| A structured agent's permission record, Stop turn, a queued prompt | `e2e-chat-rich` | default | no |

## The installers, against the newest published release

ci.yml's `release-install` job installs what a person installs, on each system, from the newest published release (t-4509). It needs the
network; `gh workflow run ci.yml --ref main -f offline=true` skips it, and `AGORA_OFFLINE=1` (or `--offline`, `-Offline`) skips the
scripts by hand. A download that fails is red, never a skip. `scripts/local-ci.sh` runs the Linux row.

| What | Script | Systems | CI |
| --- | --- | --- | --- |
| `install.sh` into a scratch `--dir` with a scratch home (no PATH change, no service): the release's checksum and signature verified, `agora --version` says the newest release, the home holds only the pinned release key | `check-release-install.sh` | Linux, macOS | yes |
| `install.ps1` the same way, under PowerShell 7 and Windows PowerShell 5.1, and the user PATH in the registry unchanged | `check-release-install.ps1` | Windows | yes |
| The desktop installers (AppImage and .deb, the arm64 DMG, the setup program): `.sha256` and the release key's `.sig` (`ssh-keygen -Y verify`, namespace `file`); from 0.3.63 the signed `agora-desktop-manifest.json` (namespace `agora-desktop-manifest`) naming the release's version and each installer exactly (ADR-0019 Amendment B) | `check-release-install.sh` | Linux, macOS, Windows (Git Bash) | yes |
| `--desktop` / `-Desktop` (ADR-0048 Amendments G and H: the scripts install the app by default, and the check passes `--no-desktop` / `-NoDesktop` unless asked): the app installed too and the release's, on the runner's own places (Linux beside the program in scratch, macOS `/Applications/Agora.app`, Windows `%LOCALAPPDATA%\Agora`); by hand only with the scripts' own `--desktop` / `-Desktop`, which replace a real app | `check-release-install.sh --desktop`, `check-release-install.ps1 -Desktop` | Linux, macOS, Windows | yes |
| The installers' refusals against a fake release host: a program or manifest that is not the release's, a downgrade, and a desktop app (installed by default; `--desktop` makes it required, `--no-desktop` leaves it out, no graphical session leaves it out) whose checksum, signature or (macOS, played by fakes) version is wrong changes nothing, and from 0.3.63 one the signed desktop manifest (written by `desktop-manifest.mjs` itself) does not name, or a manifest that is missing, of another version, changed or signed under another namespace; a running Mac app is left alone | `test-install.sh` | Linux, macOS | yes (docs job) |
| install.ps1's refusals against a fake release host, under PowerShell 5.1 and 7: a program or manifest that is not the release's, a bad checksum or signature, a downgrade, no ssh-keygen without `-Unsigned`; a relative `-Dir` made whole (F2462) and only a copy inside the profile counted as the user's (F2463); a setup (installed by default; `-Desktop` makes it required, `-NoDesktop` leaves it out) whose checksum, signature or version is wrong changes nothing, and a running app is left alone | `test-install.ps1` | Windows | yes (release-install job) |
