# The browser e2e scripts in WebKit on the Mac, 2026-12-04 (roadmap M2.5)

The desktop app's webview on macOS is WebKit, and the terminal and page fixes had been measured in three engines in a lab only. An agent
session on the Mac (Claude Code, agent-40) ran every `scripts/e2e-*.mjs` that can take WebKit twice, once in Chromium and once in
WebKit, to tell a WebKit-only failure from a script that fails anywhere.

How it was run:

- **Builds.** `target/debug/agora`, `agora-fake-agent` and `apps/web/dist` from main at `48dd8132a`. Each script started its own hub
  and node in a scratch folder (`scripts/browser-harness.mjs`): no real agent, account or token, never the machine's own Agora.
- **Engines.**
  - Chromium: Google Chrome 158 (`CHROME`).
  - WebKit: Playwright 1.65.1's WebKit build 2388 (`E2E_ENGINE=webkit`; the plugin scripts take `--engine webkit`).
  - Both ran headless on macOS 27.2.1 (Apple silicon, 10 cores), one script at a time, with nothing else loading the machine.
- **Which scripts.** All 41 scripts on the harness, plus the three plugin scripts with their own `--engine`.
  - The other 11 launch Chromium only and were not run here: `agent-rename`, `chat-follow-resize`, `chat-touch`,
    `explorer-no-bars`, `fleet-rows`, `helper-rows`, `home-no-stripes`, `midwidth`, `node-update`, `request-cards`, `terminal-paste`.
  - Two harness scripts also stop in WebKit at a Chromium-only call (CDP); see notes 4 and 5.

**Result: no failure is WebKit's.**
- 38 of the 44 scripts pass in both engines.
- Four fail the same way in both engines, because the scripts are out of date (notes 1 to 3).
- Two stop in WebKit at a Chromium-only call (notes 4 and 5).
- One failed in Chromium only, on and off (note 6).

| Script | Chromium | WebKit | Note |
|---|---|---|---|
| `audit-approval-decisions` | pass (12 s) | pass (10 s) |  |
| `board-give` | pass (7 s) | pass (6 s) |  |
| `board-identity` | pass (12 s) | pass (11 s) |  |
| `board-start` | **fail** (stopped, 22 s) | **fail** (stopped, 21 s) | 1 |
| `board-view` | **fail** (stopped, 6 s) | **fail** (stopped, 6 s) | 2 |
| `browser` | pass (7 ok, 10 s) | pass (7 ok, 8 s) |  |
| `changes` | pass (23 ok, 13 s) | pass (23 ok, 8 s) |  |
| `changes-large` | pass (9 ok, 17 s) | pass (9 ok, 15 s) |  |
| `changes-shared-folder` | pass (10 ok, 15 s) | pass (10 ok, 14 s) |  |
| `chat-history` | pass (3 ok, 23 s) | pass (3 ok, 16 s) |  |
| `chat-rich` | pass (26 ok, 19 s) | pass (26 ok, 15 s) |  |
| `connect-src` | pass (5 ok, 6 s) | pass (5 ok, 6 s) |  |
| `directories` | pass (12 ok, 10 s) | pass (12 ok, 7 s) |  |
| `directory-filters` | pass (10 s) | pass (7 s) |  |
| `dynamic-projects` | pass (10 s) | pass (10 s) |  |
| `failed-header` | pass (69 s) | pass (73 s) |  |
| `files` | pass (21 ok, 11 s) | pass (21 ok, 8 s) |  |
| `helper` | **fail** (stopped, 24 s) | **fail** (stopped, 22 s) | 1 |
| `hub-restart` | pass (17 ok, 85 s) | pass (17 ok, 85 s) |  |
| `integration` | pass (19 ok, 16 s) | pass (19 ok, 15 s) |  |
| `language-choice` | pass (11 s) | pass (9 s) |  |
| `layout` | pass (19 ok, 23 s) | pass (19 ok, 12 s) |  |
| `link-resilience` | pass (18 ok, 29 s) | pass (18 ok, 28 s) |  |
| `link-silent` | pass (13 ok, 78 s) | pass (13 ok, 77 s) |  |
| `multiple-machines` | **fail** (stopped, 12 s) | **fail** (stopped, 10 s) | 3 |
| `panes` | pass (19 ok, 11 s) | pass (19 ok, 8 s) |  |
| `phone` | **fail** (60 ok, 1 FAIL, 24 s) | **fail** (1 ok, 1 FAIL, 6 s) | 4 |
| `phone-changes` | pass (8 ok, 9 s) | pass (8 ok, 6 s) |  |
| `plugin-actions` | **fail** (19 ok, 2 FAIL, 19 s) | pass (21 ok, 9 s) | 6 |
| `plugin-gesture` | pass (15 ok, 24 s) | pass (15 ok, 24 s) |  |
| `plugin-hub` | pass (12 ok, 10 s) | pass (12 ok, 9 s) |  |
| `plugin-sandbox` | pass (45 ok, 88 s) | pass (45 ok, 90 s) |  |
| `preview` | pass (3 ok, 7 s) | pass (3 ok, 6 s) |  |
| `screen-password` | pass (13 s) | pass (13 s) |  |
| `session-options` | pass (23 ok, 22 s) | pass (23 ok, 19 s) |  |
| `sessions` | pass (5 ok, 14 s) | pass (5 ok, 13 s) |  |
| `settings-agents` | pass (6 s) | pass (6 s) |  |
| `shared-size` | pass (16 ok, 14 s) | **fail** (4 ok, 1 FAIL, 6 s) | 5 |
| `task-handoff-status` | pass (12 s) | pass (11 s) |  |
| `team-chat-reload` | pass (8 ok, 7 s) | pass (8 ok, 7 s) |  |
| `terminal-repaint` | pass (13 ok, 41 s) | pass (13 ok, 18 s) |  |
| `terminal-typing-grant` | pass (8 s) | pass (8 s) |  |
| `theme-catalog` | pass (8 s) | pass (8 s) |  |
| `theme-sync` | pass (14 s) | pass (13 s) |  |

A count of `ok` lines is given where a script prints them; the others check with `assert` and stop at the first failure.

## Notes

1. **`board-start` and `helper`: the folder step changed.** Both wait for **Use this folder** next to a prefilled path, but the
   dialog now takes the prefilled folder by itself. The button turns disabled (`busy`) and leaves the DOM as the chosen folder's card
   replaces it (`apps/web/src/components/StartAgent.tsx:366`). The script waits on a button that never comes back. The same in both
   engines. The scripts should wait for the chosen folder's card, or for the button, whichever comes first.
2. **`board-view`: a fixture title over the mesh's bound.** It makes a task titled `'A very long title '.repeat(40)` (720 bytes).
   Since `46dd77c53` (2026-12-02, G020) a title is at most 512 bytes (`crates/agora-mesh/src/dispatch.rs:12`), so `task_create` answers
   `mesh.body_too_large` and the script stops before the page is looked at. The same in both engines. A long title under 512 bytes
   keeps the check's point.
3. **`multiple-machines`: the project filter's words changed.** The check looks for `2 machine(s)`; since `07187e9d4` the filter
   uses Fluent's plural and says `2 machines`. The same in both engines.
4. **`phone` in WebKit stops at `newCDPSession`.** CDP is Chromium's, so the phone script cannot run in WebKit as it is. In Chromium
   the first run failed one check at 844×390 ("Allow is on the first screen, before any scrolling"), and a second run passed every
   check.
5. **`shared-size` in WebKit stops at `newCDPSession`** after four passing checks (the big and small windows' terminal sizes and the
   shell's), so its later checks were not run in WebKit.
6. **`plugin-actions` in Chromium, on and off.** The first run failed 2 checks (a prepared slash command, and a window that cannot
   type). Of two runs again: one failed 12 checks, starting at "on a click in the frame, open is taken", and the other passed. WebKit
   passed it. Chromium-side flakiness, to be looked at on its own; it is not a WebKit difference.

## Follow-ups

- Notes 1 to 3: the four scripts follow the current UI now, and pass in both engines.
  - `board-start` and `helper` wait for the folder the start window chose for the task and check that it is the project's.
  - `board-view` makes a title of 504 bytes and names the task's title button exactly, since its card now has a Details button too.
  - `multiple-machines` looks for `2 machines`.
- Note 6, found: Chromium runs the plugin's opaque frame in a process of its own and drops a click that comes soon after the frame
  stopped being inert. Of 36 such clicks 150 ms after the first click, 6 never reached the frame (none came later), and 0 of 36
  after 500 ms; waiting for two animation frames did not help (6 of 16 runs failed). The script now waits for the frame's own word
  that it got each click and sends a dropped one again (at most twice, each logged): 20 of 20 runs passed in Chromium, with 21 clicks
  sent again, all right after an inert frame, and 3 of 3 in WebKit with none.
- The phone note, found: the phone window takes its height from the visual viewport's resize event, which comes a moment after the
  window changed size. Turned from 390×844 to 844×390, it was still 844 px tall when the script looked (the visual viewport already
  said 390) in 10 of 27 runs, and fit 135 to 237 ms later. The script now measures Allow once the phone window fits the window:
  15 of 15 runs passed. A person turning a phone sees the bars move a fifth of a second late.
- A click a plugin frame can lose in Chrome right after it stops being inert (note 6) is in follow-ups as a low entry for the window.
- The Chromium-only scripts: in follow-ups, "More of the browser e2e scripts in WebKit" (optional).
