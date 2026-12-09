# UI round 10: the polish sweep

Date: 2026-12-09. By agent-202 for agent-204 (t-5478). Read-only: every place of the window, empty and busy, after round 9's cards
([round 9](2026-12-09-ui-round9-finish.md); its twelve findings went to t-5389–t-5395).

- **Windows:**
  - the demo window (`#/demo`) for every desktop place on sample data;
  - **a real window** on a throw-away hub with two machines (`scripts/browser-harness.mjs`, agora-fake-agent), in five states: empty
    (one machine, its project, no agents); busy (a shell, an agent that asks, one with a plan and usage, a second machine "box2",
    changed files); box2 offline; the hub offline; Locked.
- **Code:** `main` at 87c10c4d3 (the web bundle built from it; the node and hub 0.3.63).
- **Engine and sizes:** Chromium; 1440 × 900 and 1024 × 768 (each place of the icon bar), the phone at 390 × 844 (each of its screens and
  More's places); both themes. About 190 shots.
- **Measured beside each shot** (round 9's measure, agent-197's, plus a check of targets under 24 px, 44 on the phone): contrast, type
  scale and weights, spacing, motion, icons, thick left bars, tabular figures, cut or clipped text, anything past the right edge, a page
  wider than the window, internal words.
- **Files:** a chosen set in [`docs/screenshots/ui-round10-2026-12-09/`](../screenshots/ui-round10-2026-12-09/), the engine, width and
  theme in each name.

## What is already finished

- **No page is wider than its window** at any size, and no page error in any state.
- **Type, motion, icons and bars:** nothing off the type scale, no transition outside the motion tokens, no icon off the Lucide box,
  no thick coloured left bar, in any shot.
- **Contrast:** no text below 4.5:1 (3:1 large) anywhere, in either theme, except the one offline case in finding 6.
- **Round 9's fixes hold where this sweep reached them:** More's "Office", the 44 px grouping tabs, the Lock line, one request said
  once, the empty Board's words. (The trust card was not shown: this sweep's device was trusted.)

## What still looks unfinished, ranked

1. **Offline, an agent's conversation goes blank (M).** With the hub stopped, the Agents place shows the agent whose conversation had
   "hello world" and "counted" a minute before as "Nothing said yet. Tell it what to do below." Above it the list says "This view is
   from 9:47 PM", so the window claims to keep the last view and then shows none. Seen after moving between places while the hub was
   down (the conversation is read again then, and that read fails). Shots: `agents-chromium-1440-dark.png` (before),
   `offline-agents-chromium-1440-light.png` (after). Check against t-5483 (offline states) before cutting a card.
2. **At 1024 the pane's head cuts the agent's name (M).** "fake-acts · teal" reads "fake…" and its machine "lap…", while the head holds
   the state pill, three view tabs, Restart and Stop at full width. The name is what a person looks for first. Shot:
   `agents-chromium-1024-dark.png`.
3. **The phone's Office is still titled "3D Office" (S).** More, the icon bar and the place's own name say "Office" since t-5395, but
   the phone's Office page header uses `office-view = 3D Office`. Shot: `phone-office-chromium-390-dark.png`.
4. **The phone's Settings tabs run off the screen with no sign they scroll (S).** "Name and fingerprint · Appearance · Keyboard · Needs"
   ends past the edge (measured to x = 412 on a 390 px screen), with no fade or arrow. Shot: `phone-settings-chromium-390-light.png`.
5. **Phone targets still under 44 px (S).** Round 9 fixed the grouping and Board tabs; these remain:
   - Settings: the colour-scheme switch (System / Dark / Light) is 24 px tall, the section tabs 30, Edit theme and Open the gallery
     28, the language menu 29;
   - Machines: Start an agent here and New terminal 28, the machine's "More" 28 × 28;
   - Office: the project filter chips 27;
   - the start window on the phone: its close 28 × 28, the machine switch 24, Browse folders 28, the "Create a shared project
     identity" row 19.
6. **Offline, the Agents grouping tabs fall below readable contrast (S).** With the hub stopped, Project / Agent / State read 2.45:1 in
   the light theme and 3.03:1 in the dark (4.5:1 needed); Machine reads 3.97:1. Shot: `offline-agents-chromium-1440-light.png`. Check
   against t-5390 / t-5483.
7. **Internal words (S).**
   - Machines puts a **Hub** pill on the machine that runs it (`shell-machine-hub`). The UI vocabulary keeps the hub invisible ("Your
     Agora", docs/ux/visual-language.md). Shot: `machines-chromium-1440-dark.png`.
   - Settings → Agents names an agent's source "ACP registry" (`agents-source-registry`), and its untested note says "From the ACP
     registry".
8. **The phone's More pages name their way back and themselves inconsistently (S).** Settings and Machines, opened from More, say "Back
   to Home" (`focus-back`); Machines is "My machines" there (`machines-title`) and "Machines" on the desktop icon bar and page.
9. **The phone's Office speaks mouse (S).** Its hint reads "Click to inspect · Drag to orbit · Scroll or pinch to zoom"
   (`office-controls`) on a touch screen, and a lone **View** button under it does not say what it shows.
10. **A device's default name is its id (S).** Settings → Name and fingerprint shows "web-8e7bdff80a45aa46" as the device name; the
    device request card already names a device by its browser (`deviceLabel`). Shot: `phone-settings-chromium-390-light.png`.
11. **Usage shows bare numbers (S).** The project row reads "3 agents · 0" (0 of what), and "Tokens by project" shows "0 —" with an
    empty bar. Shot: `usage-chromium-1440-dark.png`.
12. **Small desktop targets (S).** The status bar's "2 machines online" and "1 needs you" are 17 px tall; the top bar's Tools and Lock
    22; a request's "Full request" 16; a tab's close 20 × 20. WCAG 2.2 asks for 24 unless spaced.
13. **At 1024 the top bar's search is cut (S).** "Search or run a co…" beside its Ctrl K chip. Shot: `settings-chromium-1024-light.png`.
14. **"Idle" twice in one pane (S).** The pane's head and the conversation's status row both carry an "Idle" pill (round 9's finding 3
    kind: one state said twice). Shot: `agents-chromium-1440-dark.png`.
15. **The side panel's request line is cut where it matters (S).** "Wants to run a command · 10 min…" in the Needs you panel: the time
    left is the part cut (t-5391 made the card two lines; the second is still too long for the panel). Shot: `agents-chromium-1440-dark.png`.
16. **Board's chosen project bolds its second line (S).** "0 tasks · 0 doing" turns bold with the name; the other places bold only the
    name of the chosen row. Shot: `board-chromium-1440-light.png`.

## Not counted (known, in flight, or deliberate)

- **Changes names a change by its folder's full path:** round 9's finding 1, a follow-up that waits for a schema step (numstat).
- **Team chat says it is empty twice** (the side list and the main area): round 9's finding 4, t-5392 in flight.
- **"Could not read or change the helper permissions" offline:** fixed by t-5476 (b21d0eab1), after this build.
- **The agent number's tooltip is its full id** ("laptop/agent-2"): deliberate (t-2346), as round 9 noted.
- **"2 files changed" in the pane's head, "1 file changed" in the turn:** two scopes (the folder, the turn), both right.
- **To check, not counted:** on the phone with the hub stopped, the connection note's top edge sits under the header in the shot; it
  may be only where the screen was scrolled.
- **Harness gaps:** Board had no Add task on a one-machine board (round 9's finding 5, worded since t-5393); the sweep's Team chat line
  was not sent (the composer sends on Ctrl+Enter); WebKit was not run this round.

## Proposed cards

| Card | Findings | Size |
| --- | --- | --- |
| Offline keeps the last conversation, and its tabs readable | 1, 6 (after t-5483 lands) | M |
| The pane head at 1024: the name first | 2, 14 | M |
| Phone words: Office, the way back, My machines, touch hints | 3, 8, 9 | S |
| Phone Settings: a strip that shows it scrolls, 44 px controls | 4, 5 | S |
| Internal words and bare numbers | 7, 10, 11 | S |
| Desktop finish: 24 px targets, the search at 1024, the side panel line, Board's bold | 12, 13, 15, 16 | S |
