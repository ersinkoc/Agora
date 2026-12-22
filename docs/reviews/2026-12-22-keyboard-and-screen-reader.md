# Keyboard and screen reader review, 22 December 2026

## Summary

The first two changes let a person keep working in Agents and hear when a request arrives or the window loses its connection. Neither change opens a dialog or moves focus. Two further changes keep the request clock quiet and restore keyboard focus after editing a card design. This review covers the daily paths in t-13079.

## Toolchain

The Linux runs used headed Chromium under Xvfb with Orca on a private session bus. The browser harness ran a disposable hub, a node and a fake adapter. The test read Orca's speech output log and Chromium's accessibility tree in English with the dark theme and Turkish with the light theme. The web build used the repository's npm scripts.

## Findings

### F518010 · Accessibility · Medium · Connection lost in silence

With focus on the navigation bar, stop the test hub. The retry button appeared in the accessibility tree. Orca read the test notices on either side of the interruption but announced zero losses in each language. The window mounted a populated status only after the link went down. Updating its text on retries also failed to announce the loss reliably.

The new case in `apps/web/src/shell/offline.test.tsx` failed before the change (one failure, five passes). In `32610d7be`, Console and LinkChip keep a polite region mounted and insert its message when the link goes down. Three runs of the offline and topFitMore suites passed (10 tests each). On the merged build Orca announced the loss once in each language through 17 seconds of retries.

### F518011 · Accessibility · Medium · A request arriving in another tab went unheard

With a terminal in front, have the fake chat request a decision. Home and the footer reflected the request, but the focused person heard zero notices in both baseline runs. The shell sets AttentionLayer to quiet, so announcing only in the floating banner still missed this case.

The regression in `apps/web/src/components/AttentionLayer.test.tsx` failed before the quiet path changed (one failure, 80 passes). In `085fbbd85` the quiet path adds a polite notice for a new arrival. Three runs passed (81 tests each). On the merged build Orca said “1 thing needs you” or “1 öğe sizi bekliyor” once in 21.5 seconds. The request remained open and the two sample notices were still audible.

### F518012 · Accessibility · Medium · A foreground request reads its clock aloud

Keep the fake chat in front and request a command. ApprovalBanner marks the entire ApprovalRequest as an alert, including AskTimes. Orca read the card and the shell count on arrival. It then read “asked 15 sec ago · 10 min left” and “asked 30 sec ago · 10 min left” on their own. Turkish repeated at 15 and 30 seconds too. The first update preceded the simulated disconnection. Both sampler notices and the Deny button were present. The background case above has no visible alert card.

### F518013 · Accessibility · Medium · Escape loses the Settings opener

Tab to Choose a design in Settings, open it with Enter and press Escape. Focus entered the editor and then fell to the document body in each language. The same editor opened from Agents returned to its button in both runs. CardThemes uses a dialog trigger there. The standalone CardDesignDialog in Settings has no trigger.

## Not reproduced

The two silences did not recur on the merged build with the same sample notices and events.

## Validation

The post-merge keyboard walks used the web build at `085fbbd85`. Each scenario began at a known route. The keys below drove the controls inside it. The initial fresh device had no trust to answer a request, so the decision runs used the browser harness's normal disposable test device.

| Path | Result in both languages |
| --- | --- |
| Home, Agents, Machines, Settings | Tab reached each navigation button. Enter changed the main place. |
| Agents, Start an agent | Tab reached the folder and radio group. Arrow keys selected the fake adapter. Enter on Start closed the dialog and added a third agent to the two fixtures. |
| Agents, open chat | Enter opened the row. Tab reached the composer. Typing a test line and pressing Enter added it once. |
| Home, Needs you | Space on Deny after the reading delay cleared the single request. A second walk used Enter. The removed button lost focus and the next Tab reached the panel divider. |
| Command palette, More, Start an agent | Opening each moved focus inside. Escape restored the original button. |
| Row details and context menu | Escape returned to the disclosure button or the agent row that received Shift+F10. |
| Submenu in More | The first Escape returned to the parent menu. The second returned to More. |
| Terminal | Ctrl+Shift+K moved focus from the terminal to the command palette. Escape returned to the terminal input. Settings → Keyboard explains this in both languages (`keys-terminal-note`). |

Checks on the merged build used `npm run gen`, `npm run build` and `npm test -- --maxWorkers=4` in `apps/web` (6,699 passed). From the root, `node scripts/e2e-banner-clear.mjs`, `node scripts/e2e-link-reconnect.mjs` and `node scripts/e2e-reachable.mjs` passed with each of `E2E_ENGINE=chromium` and `E2E_ENGINE=webkit` (178/178 reachable in each). `node scripts/visual-regression-docker.mjs` passed 28/28.

The agent actions menu, card editor from Agents, project filter, pane menu, chat history and plan limits all returned to their openers. In 60 snapshots across both languages the accessibility tree had no unnamed buttons, menu items, links, tabs or dialogs. Focus checks sampled computed styles and screenshots, including the composer, submenu, start dialog and Deny button.

## Follow-up validation

The next regression tests failed on the original alert, the generic request count and the missing focus return. Three runs of the focused tests passed after the changes (174 request and chat tests plus 24 editor tests per run).

For F518012 the shell announces the name and action once. An agent state arriving just before a request waits up to half a second for the more specific announcement. The card and its controls appear immediately. Outside the shell only the stable request title is an alert. The clock stays readable on demand.

In the second Orca walk the foreground chat and the background chat with a terminal in front each produced one request announcement in each language. Orca said “fake-adapter · mint wants to run a command” or “fake-adapter · mint bir komut çalıştırmak istiyor”. Neither the 15 nor the 30 second update interrupted the person. The connection loss still sounded once through retries.

For F518013 the standalone Settings editor remembers its opener when focus enters. Escape returned focus to Choose a design in both languages. The editor opened from Agents still returned to its original button.

## Boundaries

These are sampled paths with fake agents and a local test binary. Other screen readers, native desktop clients, every possible dialog, real accounts and operating system accessibility settings were **not run**. The language and theme were paired, so this is not a four-way matrix.
