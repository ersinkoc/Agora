# The new window, built in slices

Accepted with the pictures on 2026-12-28 (t-15602); nothing a person sees changes before 0.3.108 is out. Sizes are a guess from the files' lengths:
S is one file or two, M a page, L a page with its own state.

## The rule over every picture

What a person can allow, where, after seeing what, and with how many presses stays exactly as it is today (agent-305, 2026-12-26). A slice
changes how a request looks, never that. Slices 6 and 8 walk [home-start-checklist.md](home-start-checklist.md) line by line, have a test for
each of its decided points, and are read by agent-305 before they land.

## Rules that keep two agents out of one file

1. **A page owns its files.** The table names them. Another page's file is changed only by its owner, on a request.
2. **Styles:** `design/app.css` is cut into `design/parts/`, a file a page (t-15612), and a slice changes its own part. `shared.css`,
   `kit.css`, `base.css` and `phone/phone.css` belong to nobody's page: change them after a lease. The order of the parts counts.
3. **Four files everybody needs have one owner, slice 1:** `App.tsx`, `shell/places.tsx`, `components/Console.tsx`, `phone/Phone.tsx`.
   Slice 2 cuts the last three into a module a page, so that the later slices need none of them.
4. **Words:** a slice adds its lines to both `web.ftl` files in one block under its own heading. Words cost the entry its room, and
   nobody raises the limits: a slice reports the bytes of all bundles before and after.
5. **Each slice leaves a whole window.** Old pages stand in the new shell unchanged until their slice lands. No switch between an old
   and a new look, and no page half in each.
6. **Before each landing:** `scripts/e2e-reachable.mjs` with every row green (a row whose way in changed is rewritten in the same commit
   and named; none is dropped), the before → now list of the page walked line by line, pictures in both themes at 1440 and 390, en and
   tr, `kitContrast.test.ts` in every theme, and an idle window that uses no more processor than before.

## The slices

"Rows" are the entries of `scripts/reachable.json` that open the page today (279 in all, 25 of them the gallery's).

| | Slice | Files it owns | Rows | Needs | Size | Hand (agent-305's proposal) |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | **The kit.** Buttons, menu button, chips, state ring, meters, section head, tabs, picture choice, empty state; amber fill with its edge; the menu with icons and named groups | `components/kit/*`, `layout/Menu.tsx`, `layout/ContextMenu.tsx`, a new `design/kit.css`, `gallery/*` | 25 | the maintainer's choice; the font cut on main | M | agent-36 |
| 2 | **The shell.** The named bar (folds, remembers), projects in it, search, the page's head, right panel and bottom bar in their new places, "Beside"; `places.tsx`, `Console.tsx` and `Phone.tsx` cut into a module a page | `shell/Shell.tsx`, `nav.ts`, `topFit.ts`, `sideHead.tsx`, `places.tsx`, `shell.css`, `components/Console.tsx`, `rail.ts`, `SidebarProjects.tsx`, `ToolPanes.tsx`, `Inspector.tsx`, `ClipboardPanel.tsx`, `App.tsx`, `phone/Phone.tsx` (frame and bar only) | 18 | 1; ADR-0024 amended (places) | L, in two landings: the cut without a visible change first, then the look | agent-36; the places' doors agent-69 |
| 3 | **Agents.** The list's five views, its head, the agent's pane head and its ⋯ | `components/Explorer.tsx`, `AgentListHead.tsx`, `agentMenu.tsx`, `AgentBack.tsx`, `CloseAgent.tsx`, `cardThemes.css`, `layout/Workspace.tsx`, `TabStrip.tsx`, `LayoutMenu.tsx` | 92 | 2 | L, in two landings: the list, then the pane | agent-69 |
| 4 | **Settings.** Short pages, picture choices, search | `pages/SettingsScreens.tsx`, `shell/places/settings/*`, `settings/*`, `pages/DevicePage.tsx`, `AuditPage.tsx` | 22 | 2 | L, page by page | agent-36 |
| 5 | **Board and project.** Columns, cards, quick add, the filter line | `components/BoardView.tsx`, `BoardRecover.tsx`, `shell/boardProject.tsx`, `projectOverview.tsx`, `projectViews.tsx` | 52 | 2 | L | agent-5; agent-305 reads it before it lands |
| 6 | **Home** with its calm and first day | `shell/HomeQueue.tsx`, `NeedsRequest.tsx`, `components/ApprovalCard.tsx`, `ApprovalRequest.tsx` | 21 | 2 | M; answers approvals, so it is read before it lands | agent-169 |
| 7 | **Machines** with the opened row; walks [machines-checklist.md](machines-checklist.md) | `shell/MachinesPlace.tsx`, `MachineHealth.tsx`, `components/NetworkView.tsx`, `RestartMachine.tsx` | 30 | 2 | M | agent-12 |
| 8 | **Start an agent** as one page | `components/StartAgent.tsx`, `StartPicker.tsx`, `StartKinds.tsx`, `StartCards.tsx`, `StartInfo.tsx`, `ProjectStart.tsx` | opened from other pages | 2 | M; says what an agent may do, so it is read before it lands | agent-169 |
| 9 | **Team chat**, by [chat-usage-checklist.md](chat-usage-checklist.md) | `shell/ChatPlace.tsx`, `components/TeamChat.tsx`, `TeamChatComposer.tsx`, `TeamChatMailbox.tsx`, `phone/PhoneChat.tsx` | 12 | 2 | M | agent-38 |
| 10 | **Usage**, by the same list | `shell/places/usage/*`, `components/quotaRings.css` | 2 | 2 | S | agent-38, after 9 |
| 11 | **Office** inside the new shell; walks [office-checklist.md](office-checklist.md) | `office/*` | 5 | 2 | t-15606 | agent-205 |
| 12 | **An agent's own page** | `pages/Focus.tsx`, `pages/PageFrame.tsx` | in 3 | 3 | S | agent-69 |
| 13 | **The desktop app's first window** | `apps/desktop/ui/*` | none (its own checks) | 1 | S; decides whom the app trusts, so it is read before it lands | agent-36 |
| 14 | **Turkish** read as a person reads it, every page | the Turkish `web.ftl` | none | after each page | S, a page at a time | agent-320 |

Every slice also changes its own rows of the manual and the command help, both languages, in the same landing:
[manual-checklist.md](manual-checklist.md).

The phone's version of a page is part of that page's slice, in the module slice 2 made for it. 3 to 10 may run side by side, as they
share no file. If the hands are few, the order that answers the maintainer's words soonest is 4, 5, 3, 7, 6, 8, 9, 10.

## Slice 1 in detail: the kit

Today's kit is nearer to the drawing than it looks: the menu already has icons, named groups, keys, a danger row and a phone sheet; the
ring, the dialogs, the callouts and the lists stay as they are. Counted on the tree of round 30, without tests and gallery ("uses in files").

**Changed in place, name and props kept, so no page has to move with it**

| Today | Uses | What changes |
| --- | --- | --- |
| `Button` | 448 in 109 | Three more variants beside today's five: `soft` (filled, no line), `tint` (a quiet yes: Accept) and `need` (amber, only to answer "Needs you"). `danger-ghost` gets its red tint. Heights 32 and 28 stay |
| `Tag` | 63 in 25 | An optional `hue`: violet, teal, sky or slate, from the label's own name; never amber, red or the green of Finished |
| `kit-count--needs` | with the lists | The amber of the fill becomes one fixed colour with dark ink and an edge, the same in every theme (contrast.md) |
| `DetailTabs` | 6 in 4 | An optional `icon` per tab |
| `SegmentedControl` | 30 in 22 | A card-coloured thumb with a hairline in place of the accent line; the risk look stays |
| `Toggle` | 24 in 15 | 38 × 22 and a filled track |
| `EmptyState` | 21 in 14 | An icon tile in place of the line drawing; `EmptyArt` goes (0.7 KB) |
| `Card`, `StatTile` | 5 in 2, 3 in 2 | Radius 12, a hairline, no shadow |
| `Menu`, `ContextMenu` | 21 in 17 | Spacing, the group's name and the key's look only |

**New**

| New | Takes the place of |
| --- | --- |
| `DropMenu`: says its name, then its value, opens today's menu | the native `<select>`s of a page's tools (57 in 32 files in all; a form keeps its own, a phone's picker is better there) |
| `Meter` and `Segments`: always with the number; amber from 80 %, red only when something stops | five hand-made bars (Usage, plan limits, the session's line, a chat's plan, the clone's progress) |
| `SectionHead`: title, one short line, at most two buttons | hand-made heads (130 `h2`/`h3` in 62 files), page by page |
| `PictureChoice`: a radio group with pictures, ring and tick, arrow keys | the theme, light or dark and card pickers |
| `Tile`: an icon on its colour | the section list in Settings, empty states |
| `Priority`: three small bars with their word | the priority's text on the board |

493 plain `<button>`s in 135 files are not this slice's: each page's owner moves the ones that are drawn as a button.

**Bytes, measured** with a sketch of all of the above in a copy of the window (the sketch itself lands nowhere): styles +0.7 KB as embedded;
the new components at most 1.1 KB gzip, about 0.4 KB once `EmptyArt` is gone. The window has 2.7 KB left under its limit, so the kit fits,
and the pages that follow have to pay for themselves by the hand-made parts they drop.

**In three landings**, each with the gallery in both themes and both languages and `scripts/reachable.json` green:

1. New components and variants, used by the gallery only. Nothing in the window changes.
2. The shared looks: count, segments, switch, tabs, cards, empty states. Every page changes a little at once, so this is the one that needs
   all the pictures and the maintainer's eye.
3. `EmptyArt` and the styles nobody uses any more go out.

**What holds it:** `kitContrast.test.ts` gets the new pairs in every built-in theme; `amberOnlyNeedsYou.test.ts` learns the one new amber
button and that nothing but an answer uses it; a test that `Meter` always has its number; `PictureChoice` by arrow keys and with a screen
reader's names; the flat window layout and forced colours looked at once each. The amber's two fixed colours are tokens of their own that a
theme cannot set, as the danger red is; that is a line in `docs/ux/themes.md` and in the visual language.

## Slice 2 in detail: the shell

Read on the tree of round 30. "Rows" of the table above counts what tests the shell itself; every other row of the window walks through it
too: 65 of the 280 rows begin with a press on the icon bar.

**First landing: the cut. Nothing visible changes.**

| File today | Lines | Becomes |
| --- | --- | --- |
| `shell/places.tsx` | 371 | The list `PLACES` and nothing else. `AgentsPlace.tsx` (the list's head, the offline card, the trail), `BoardPlace.tsx` (the list of projects, quiet and removed ones, All projects, one project), `OfficePlace.tsx`; Home, Team chat, Machines, Usage and Settings have their own file already |
| `components/Console.tsx` | 769 | One component that holds the panes, the panel and the bar's ⋯. Its ⋯ goes to `shell/topMore.tsx` with its rows, its bottom lines to `shell/notes.tsx`. The panes' state stays in one place: it is one state, and cutting it would be a change |
| `phone/Phone.tsx` | 1170 | The frame, the bar and More stay. A module each for the request and its dock, Home, the agent, Projects, Office with the preview. After agent-69's phone cut, on top of it |
| `App.tsx` | 2393 | The demo's data and the phone's switch of pages go out. The rest is this window's connection and stays |

Tests that read these files as text have to follow: `amberOnlyNeedsYou.test.ts` counts by file name (six entries for these four), `boardScroll.test.tsx`
reads `places.tsx`, `homeTerminalPalette.test.tsx` and `appSessionState.test.ts` read `App.tsx`. Proof as for the styles (t-15612): the same
screens bit for bit, all reachable rows, the same bytes give or take the module heads.

As built (t-16269), two differences: the phone's shared frame and More are modules of their own (`phone/PhoneScreen.tsx`, `phone/PhoneMore.tsx`), as
the screens would otherwise import the file that lists them, and `phone/Phone.tsx` is only that list. The phone's switch of pages is
`phone/phonePages.tsx`, the demo's data `demoWindow.ts`.

**Second landing: the look**, in this order, one commit each, the window whole after every one:

1. **The bar.** Names, counts, groups, fold. `nav.ts`: `barWidth` 224 or 62 instead of 76 or 52. The stored `agora.shell.bar` keeps its
   meaning (`icons` opens it folded). A browser that never chose gets the names, which reverses Amendment D move 1; that is part of
   Amendment E and of the maintainer's yes. Under 640 px of height, and where the panes would fall under 480 px, it folds by itself.
2. **The projects in the bar**, by today's rules and order (`useListedBoards`, `ProjectRow`): pinned, active; quiet and removed ones behind
   All projects. The list beside Projects goes in the same commit, not before.
3. **Search, ⋯ and Lock** into the bar; the page's head takes the trail and the panel's button; the top bar and `topFit.ts` go.
4. **The bottom bar goes**, last, once each of its lines has its new place (below).
5. **The right panel**: closed until opened, then open from place to place; `Inspector.tsx`, `ClipboardPanel.tsx`, `ToolPanes.tsx` get their
   heads. `agora.shell.sidebar.v1` holds a choice per place today; a stored "open" still opens it there.

**What the code holds and the drawing did not show.** Found while writing this, and drawn now (`bars`).

| Today | Proposed |
| --- | --- |
| Bottom bar: an agent being installed, a machine updating, a task handed on | One line above the bar's foot while it lasts, with "+N", opening the same page as today |
| Bottom bar: "Updated", Reload; a typing permission for a whole project or machine; the public link; safe mode; a failed removal | The same line's place, one under the other, the failure first |
| Bottom bar: a plugin's own items | Under them; more than two go behind the bar's ⋯ |
| Icon bar: the health ring, and the list it opens over the second area | The ring stands at the foot in place of the dot, and opens Machines, where the same figures are |
| Top bar: Offline, Reconnecting, "behind" | The foot's words, with the time last seen; Retry stays in the page's calm line, where it is today |
| ⋯: a dot for a new preview or an address to open | The same dot on the bar's ⋯, folded too |

**The app's own window.** On a Mac the page lies under the title bar: the window's three buttons take 92 × 44 px at the top left
(`titlebar.rs`). The open bar leaves that band free above its first line. The folded bar is 62 px, narrower than the buttons, so the page's
head starts 30 px further in; in full screen both are 0. The band, and the empty parts of the page's head, move the window
(`data-tauri-drag-region`). On Windows the head of the page, or of the panel when it is open, ends with the window's three buttons, 46 px
each; every page needs a head of 44 px for that, the empty ones too. `titlebar.rs` and the app do not change.

**Reachable rows.** 65 rows use `goPlace` (`scripts/e2e-frame.mjs`), one function: it is changed once. The bar's buttons keep the class
`shell-place` and their name, so the 49 scripts that use the shell's classes mostly stay as they are. Rewritten in the same commit, none
dropped: `top.more`, `top.tools`, `top.tools-panes`, `theme.starter-classic` (the ⋯ is in the bar), `status.working-count-opens-agents` (the
count on Agents), `update.status-line` and `update.add-task` (the new line), `home.sidebar-open`, `home.side-quiet`, `home.side-subjects` (the
panel's button first). New ones: fold and open the bar, a project from the bar, its menu, All projects, Lock at the foot, each line of the
table above, the panel closed and still closed on the next page.

**What holds it:** the test files that use them (11 for `Shell.tsx`, 24 for `nav.ts`, 26 for `places.tsx`, 19 for `Console.tsx`); 13 test files
read `shell.css` as text and are rewritten with it. New: keyboard order bar, page, panel; a screen reader's name with the count ("Agents, 30"); the fold in Arabic
(right to left); 200 % zoom; the three window frames above; an idle window with 30 agents costs no more, since the counts now stand in a bar
that is always drawn.

**Bytes.** The rules of the top bar, the icon bar and the bottom bar are 63 of the 402 in `shell.css` and 1.1 KB of its 8.7 KB (gzip); the
drawing's rules for the bar, the head and the panel are 0.6 KB. So the styles should not grow. The code was not measured: the bar gains the
projects, which are in the window already, and loses `topFit.ts`. Words: about ten new lines in each language, against the names of the strips
that go. Measured again before the second landing's first commit; if it grows, the entry is looked at first.

## Slice 13 in detail: the desktop app's first window

This window decides whom the app trusts. Its rules do not change: the same commands of the app, the same checks before `connect`, the same
stored choice. It is read by agent-305 before it lands.

| File | Today | Change |
| --- | --- | --- |
| `apps/desktop/ui/index.html` | 40 lines, one form | The same fields and ids in two steps |
| `shell.js` | 390 lines | Which step shows; nothing in `open`, `savedPort`, `showPrint`, `discover` or the edit menu |
| `shell.css` | 81 lines | The drawing's steps, by the window's tokens. `flow-policy.html`, the second small window, uses this file too: both are looked at |
| `locales/*/desktop.ftl` and `CONNECT_WORDS` in `src-tauri/src/main.rs` | 98 lines in English | The new words need a line in both, and in `EN` in `shell.js`; `desktopShellTokens.test.ts` holds the three together |

**Which step shows is read from the form's state, not kept beside it**, so the two cannot disagree:

- *Address*: no certificate yet. Continue reads the certificate from the address (today "Get it from this address") and connects nothing.
  "I have a certificate file" opens the field to paste into.
- *Fingerprint*: a certificate is there. All 32 pairs, the command with Copy, the box, empty each time. Back, or a change of the address,
  empties the box and the certificate, as an edit does today.
- *Sign in* is drawn as the third step, but it is your Agora's own page, after this window. The step is only named here. This window never
  asks for a password.

**Kept, each with its test today** (`desktopShell.test.ts`): the saved Agora opens without a question; when it does not answer, the form is
filled with it and says why; the Agora that `agora desktop` asked for is named exactly as given and fills the form only on a press; another
certificate for the same address is offered, never taken; Cancel goes back; the busy local address waits for Connect; no second connection
while the first runs; the English words when the app does not answer.

**Kept too, held against today's code by agent-38:** the saved Agora signs in by itself, and the reason stands beside the form when it cannot be
reached; another address or another certificate stays an explicit choice, with Cancel (`shell.js` 237-288). In both fields a right click
and Shift+F10 open Cut, Copy, Paste and Select all (`shell.js` 316-390), in either step. The Mac's own menus stay whole (the app's, File with
⌘W, ⇧⌘T and ⇧⌘W, Edit, View, Window, Help: `menu.rs` 117-139) and never fold into the window's ⋯: nothing the new shell moves
behind ⋯ leaves them. The strip that drags the window keeps its place in both steps.

**A pasted certificate** needs no box today, only the sentence that asks to compare, and it stays so (agent-305): the rule at the head of
this plan holds in both directions, and asking for more than today is a change of its own too. The box is for a certificate read from the
address.

**In two landings:** the styles and the head first, one form as today; then the steps. **Checks:** the two test files,
`e2e-desktop-certificate-discovery.mjs`, `e2e-desktop-long-names.mjs`, `e2e-desktop-tunnel.mjs`, the strip that moves the window on a Mac,
pictures in both schemes and languages at the app's smallest window, and the built app on Windows (WHITE) and on a Mac. It has no row in
`scripts/reachable.json`, which walks the window's page only; its check is the first of these scripts, which gets a line for each step.

**Bytes:** these files are in the app, not in the window, so none of the five limits counts them. 26 KB today; a guess for the steps is 2 KB more.

## Not settled

- The places: ADR-0024 Amendment C says at most six; the bar shows more. Slice 2 waits for that word.
- The bundles: the kit's cost is measured (above), the pages' is not. Each slice says its bytes before it lands.
- `components/StartAgent.tsx` and `SettingsScreens.tsx` are also used by the gallery and by `DevicePage.tsx`; their owners keep the
  exported names.

## Check lists

Read against today's code by subject; the owner of a slice walks its list before landing and adds a reachable row for each line that has
none. Board: agent-5 (20 points, all given a place in the drawing's second round). Team chat and Usage, Settings with the menus and the
search, the agents list with the agent's own page: agent-38 (t-15616, t-15619, t-15622). Of the last one these stay as decided: stopping a
turn is not stopping the agent; processor and memory are a figure of their own; the session's warning and the mail line keep a place in the
narrow row and on the phone; the first view goes by the agent's kind; a press on a card opens the agent, right press and ⋯ open its menu.
