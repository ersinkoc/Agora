# UI round 9: the finish audit

Date: 2026-12-09. By agent-197 for agent-204 (t-5309). Rounds 5–8 compared the window with the frames
([round 8](2026-12-09-ui-round8-gaps.md)). This round is about **finish**: what keeps the window from looking and feeling like a
polished native app, beyond matching the frames.

- **Windows:**
  - the web app's demo window (`#/demo`), served by its Vite dev server, as in round 8;
  - **a real window** on a throw-away local hub and node (`scripts/browser-harness.mjs`), with a shell and agora-fake-agent agents
    (one that asks, one that acts without asking). So the hub-only surfaces are in it: the first run, Lock, Team chat's composer,
    Board's Add task, the pane head's Restart and Stop, Settings' hub pages, a request from Needs you to Allow, the typing OK bar,
    empty and loading states, toasts, menus, context menus, dialogs and tooltips.
- **Code:** `main` at 09d456bc7 (the web bundle and the `agora` binary built from it).
- **Engines and sizes:** Chromium and Playwright's WebKit 2388 (the desktop app's engine); 1440 × 900 and 1280 × 800 with the right
  sidebar open; the phone at 390 × 844 (a touch screen); both themes.
- **Measured beside each shot** (leads for a person who looks at the pictures, not verdicts):
  - **type:** font sizes off the scale (12, 13, 14, 16, 20, 28 px at the default text size), weights other than 400/500/600/700,
    line heights that differ between neighbours of one size, numbers in a column or a count without tabular figures;
  - **spacing:** paddings, gaps and margins off the 4 px unit (2 px allowed for hairlines), neighbours whose edges or baselines miss
    each other by 1–3 px;
  - **states:** each control's hover, pressed, focus ring (`:focus-visible`) and disabled look, along the keyboard path (Tab from the
    top bar through the rail, the list and the pane);
  - **motion:** transitions outside the motion tokens (120, 200, 320 ms; ease-standard, ease-emphasis), and what jumps or flashes on
    load (a shot every 100 ms over the first second);
  - **empty, loading, error and offline:** the window with no agents, with the hub stopped, and each list empty;
  - **icons:** sizes, stroke widths and their centre against the text beside them; any icon that is not Lucide;
  - **colour and contrast:** text below 4.5:1 (3:1 when large) on its own background, in both themes; colour used outside its
    meaning (ADR-0024); thick coloured left bars;
  - **wording:** internal terms in visible text or in a control's name; long text in narrow places.
- **Files:** a chosen set of shots in [`docs/screenshots/ui-round9-2026-12-09/`](../screenshots/ui-round9-2026-12-09/), the engine
  and theme in each name; the before/after frames for the top 5 in [`docs/ux/mockups/2026-12-round9/`](../ux/mockups/2026-12-round9/)
  (design tokens only, both themes).

## What is already finished

Measured in both engines, both themes, at 1440, 1280 and on the phone (226 shots of the real window, 104 of the demo window):

- **Contrast:** no text below 4.5:1 (3:1 large) on its own background, anywhere, in either theme.
- **Keyboard:** the 40-stop Tab path from the top bar through the rail, the list and the pane shows a focus ring at every stop.
- **Load:** nothing flashes and nothing moves; the window is settled by its second frame (200 ms), cumulative layout shift 0.
- **No sideways scroll** at any size, **no thick coloured bars**, **no internal ids in visible text** (the only id is the agent
  number's tooltip, which is deliberate: see "Not counted").
- **The engines agree:** a shot from Chromium and its WebKit twin differ in under 3 % of their pixels (font rendering), except the
  first load frame (see "Not counted").
- **The demo window** measures clean apart from the phone's touch sizes (round 8's fixes hold).
- **Menus, the command palette, dialogs, Settings' pages, Machines, Usage and the pane's chrome** read as one kit: same radii, the
  same small buttons, icons of one stroke, states in their tint with a word beside the colour.
- **First run** has a clear single path (Start an agent, Add a machine, the command to copy), and **Lock** signs out at once.

## What still looks unfinished, ranked

Ranked by what a person notices first. Size: S ≤ 1 h, M 1–2 h, L more (split it).

1. **Changes names a change by its folder's full path (M).** The one row's title is the absolute path
   (`/home/…/agt-…/proj`), its second line "laptop · Shared folder · changes belong to the workspace", and the rest of the place is
   empty: a person sees a file-system path where every other place shows a project name, and must click again to see what changed.
   Fix: the project and branch as the title, the folder as the second line cut from its start (whole in the tooltip), the changed
   files listed under the row. `components/Inspector.tsx:202` (the shared-folder branch uses `FolderPath` as the title).
   Shots: `changes-chromium-1440-dark`, `changes-webkit-1440-light`. Frame 1.
2. **Offline, the window contradicts itself (S).** With the hub stopped the banner says the connection is down, but the status bar
   still says "1 machine online" (only its dot goes hollow), the list column's machine dot stays green, and "Retry now" is offered
   twice (the banner and a top-bar chip beside "Offline"). Fix: the status bar says "Offline" and the machines' last-seen time, the
   machine dot follows the link, Retry only in the banner. `shell/Shell.tsx:109` (status bar), `components/Console.tsx:639,696`
   (the top-bar chip), the list column's machine row in `shell/places.tsx`. Shots: `offline-chromium-1440-dark`,
   `offline-webkit-1440-dark`. Frame 2.
3. **One request is said three times, and the sidebar's card wraps (M).** Home shows the request card, then the agent's tile repeats
   it ("Asks: run_command · ls"); the right sidebar's card puts "fake-asks · mint wants to run a command" on three lines at 300 px.
   Fix: the tile says only its state when a request card for it is on the page; the sidebar card is one line for the agent, one for
   the ask. `components/AgentTile.tsx` (`fleet-tile-asks`), `shell/NeedsRequest.tsx` (the sidebar card). Shots:
   `home-chromium-1440-light`, `home-webkit-1440-dark`, `usage-chromium-1440-dark` (the sidebar). Frame 3.
4. **Empty places say they are empty twice or three times (S).** Team chat: "No messages yet" in the room's row, in a note under the
   rooms, and as the main area's empty state. Needs you: "All calm. Nothing needs you." in the list column and again as a line at
   the top of a blank main area. Home: the calm strip and the right sidebar both say "All calm". Fix: the list column lists what
   there is, the main area holds the one empty state with its picture. `shell/ChatPlace.tsx`, `shell/places.tsx:136` (`SideCalm`),
   `components/AttentionStrip.tsx:11`. Shots: `chat-room-chromium-1440-dark`, `needs-after-allow-chromium-1440-dark`. Frame 4.
5. **An empty Board gives a person nothing to do (S).** A project on one machine has that machine's board, which the window cannot
   add to (Add task is only on a shared board, `BoardView.tsx:420`); the empty state says only "Tasks that agents add for this
   project appear here." Fix: a second line that says how a task gets there for this board, and the one action the window has (the
   builder checks the words against `docs/ux/task-board.md`). `components/BoardView.tsx:425`, `board-view-empty-hint` in
   `locales/*/web.ftl`. Shot: `board-show-chromium-1440-light`. Frame 5.
6. **Text cut where it matters (S).** On the phone the chat composer's Mode button reads "Bypass Permissions (do…": the words cut
   are "does not ask" (the red bolt beside it still says it, without words). In the Needs you list the second line "wants to run a
   command · laptop" is cut at 1440 and 1280; Usage's "Fullest context" cuts the agent's name to "fake-free ·…" beside a long empty
   bar. Fix: on a narrow composer the Mode button may take the row's whole width (Model wraps under it) before it cuts; the list's
   second line puts the machine first; Usage's bar gives way before the name. `components/SessionBar.tsx` (the Mode button),
   `shell/places.tsx` (the Needs list row), `shell/places/usage/index.tsx`. Shots: `phone-agent-chromium-dark`,
   `usage-chromium-1440-dark`.
7. **The tab context menu's left edge is uneven (S).** "Close tab", "Reopen closed tab", the split items and "Copy agent name" have
   icons; "Close other tabs", "Close tabs to the right", "Close all tabs here" and "Close all" have none, so their words start at the
   icon column. Fix: an icon for each, or the empty icon slot kept. `layout/Workspace.tsx` (the tab menu). Shot:
   `agents-tab-menu-chromium-1440-light`.
8. **The phone's first screen (S).** The "This device is not trusted yet" card's **Settings** is a small box beside full-width Review
   and Deny below it; More calls the place "3D Office" while the rail and the place's own title say "Office". Fix: Settings as a
   full-width secondary button; More uses `shell-place-office`. `phone/Phone.tsx:423` and the trust card in `phone/Phone.tsx`.
   Shots: `phone-home-chromium-dark`, `phone-more-webkit-light`.
9. **Lock lands on the first sign-in page (S).** After Lock the window shows "Sign in to your Agora" with the command to run, the same
   page as a first visit: nothing says the window was locked or that agents keep running (`lock-now-hint` says so, but only in the
   button's tooltip). Fix: a line on the sign-in page after a lock, "Locked. Agents keep running." `pages/SignIn.tsx` and
   `locales/*/web.ftl`. Shot: `lock-webkit-1440-light`.
10. **Two sizes off the type scale (S).** The rail's needs count is 11 px (`.shell-count`, `shell/shell.css:151`, fixed px, not a
    token); a chat plan's "1 of 2 done" is 10.4 px (a `<small>` inside 13 px, `components/ChatEntry.tsx:493`). Fix: 12 px
    (`--text-12`) for both.
11. **The palette's "Close agent" rows look like "Open" rows (S).** Typing an agent's name lists "Open fake-asks · mint" and "Close
    agent: fake-asks · mint" with the same avatar and weight; closing ends the agent (after a confirm). Fix: the close rows after a
    divider, with the stop icon in place of the avatar. `components/agentMenu.tsx`, the palette's agent rows. Shot:
    `palette-typed-chromium-1440-dark`.
12. **Touch sizes on the phone (S).** The Agents list's Machine / Project / Agent / State switch is 31 px tall (29–48 px wide);
    Board's column tabs are 44 px tall but 41 px wide. Fix: 44 px for both (`--tap`). `components/GroupByControl.tsx`, `phone/Phone.tsx`
    (Board tabs).

## Not counted (minor, or out of reach)

- **The agent number's tooltip is its full id** ("laptop/agent-1", and "Agent laptop/agent-1" for a screen reader). The measure flags
  it as an internal term, but it is deliberate (t-2346, `components/AgentNumber.tsx`): it is how agents and reports name an agent.
- **Font weights 550 and 650** (status pills, setting labels, avatars, the sign-in title): the kit's own weights in `design/app.css`,
  used the same way everywhere; the variable font draws them. Not off-system.
- **The first load frame in WebKit is black** in both themes for under 100 ms (Chromium paints the theme's surface at once). Likely a
  headless WebKit artefact before its first paint; worth one look in the desktop app (if real: a `background` for the page's
  scheme in `apps/web/index.html`).
- **Motion and icons** could not be measured at runtime (the harness runs with reduced motion; vendored Lucide icons are
  `aria-hidden`). From the code: `duration-150` is used about 20 times beside the motion tokens (120/200/320 ms), and hand-drawn
  SVGs remain in `LayoutMenu`, `StateBadge`, `PromptBox`, `ChatEntry`, `FleetMap`, `ThemeEditor` and `EmptyArt`. Both are leads for a
  sweep, not something a person notices first.
- **Harness gaps, not product faults:** the audit script could not reach the pane's "…" menu or the phone More list's rows by its
  selectors, and Board had no Add task for the reason in finding 5.

## Proposed cards for round 9

Independent where possible, so 3–4 agents can build them in parallel: each card names its files, and cards that share a file say so.

| # | Card | Size | Files | From |
| --- | --- | --- | --- | --- |
| A | Changes: project and branch as the row's title, the folder second, the changed files under the row | M | `components/Inspector.tsx`, `locales/*/web.ftl` | 1 |
| B | Offline says so everywhere: status bar words, the machine dot, one Retry | S | `shell/Shell.tsx`, `components/Console.tsx`, `shell/places.tsx` (machine row only) | 2 |
| C | A request said once: the tile's state only, the sidebar card in two lines | M | `components/AgentTile.tsx`, `shell/NeedsRequest.tsx` | 3 |
| D | Empty states once: Team chat, Needs you, Home's calm strip | S | `shell/ChatPlace.tsx`, `shell/places.tsx` (`SideCalm` only), `components/AttentionStrip.tsx` | 4 |
| E | Board's empty state says how a task gets there | S | `components/BoardView.tsx`, `locales/*/web.ftl` | 5 |
| F | Finish bundle: cut menus and the Usage name (6), tab menu icons (7), type sizes (10), palette close rows (11) | M | `components/SessionBar.tsx`, `shell/places.tsx` (Needs list row only), `shell/places/usage/index.tsx`, `layout/Workspace.tsx`, `shell/shell.css`, `components/ChatEntry.tsx`, `components/agentMenu.tsx` | 6, 7, 10, 11 |
| G | Phone and Lock: trust card button, "Office" in More, touch sizes, the line after a lock | S | `phone/Phone.tsx`, `components/GroupByControl.tsx`, `pages/SignIn.tsx`, `locales/*/web.ftl` | 8, 9, 12 |

Shared files: B, D and F touch `shell/places.tsx` (different rows: B the machine row, D `SideCalm`, F the Needs list row), so they
go one after the other; A, E and G add strings to `locales/*/web.ftl` (separate keys, a plain merge). So A, C, E and F can go to four
agents at once, then B and G, then D. Each card checks its place in both themes and engines with the visual regression run, as
ADR-0024 asks.
