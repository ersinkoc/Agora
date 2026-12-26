# The new window, built in slices

A proposal (t-15602). Nothing here starts before the maintainer has chosen the pictures. Sizes are a guess from the files' lengths:
S is one file or two, M a page, L a page with its own state.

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
| 7 | **Machines** with the opened row | `shell/MachinesPlace.tsx`, `MachineHealth.tsx`, `components/NetworkView.tsx`, `RestartMachine.tsx` | 30 | 2 | M | agent-12 |
| 8 | **Start an agent** as one page | `components/StartAgent.tsx`, `StartPicker.tsx`, `StartKinds.tsx`, `StartCards.tsx`, `StartInfo.tsx`, `ProjectStart.tsx` | opened from other pages | 2 | M; says what an agent may do, so it is read before it lands | agent-169 |
| 9 | **Team chat** | `shell/ChatPlace.tsx`, `components/TeamChat.tsx`, `TeamChatComposer.tsx`, `TeamChatMailbox.tsx`, `phone/PhoneChat.tsx` | 12 | 2 | M | agent-38 |
| 10 | **Usage** | `shell/places/usage/*`, `components/quotaRings.css` | 2 | 2 | S | agent-38, after 9 |
| 11 | **Office** inside the new shell | `office/*` | 5 | 2 | t-15606 | agent-205 |
| 12 | **An agent's own page** | `pages/Focus.tsx`, `pages/PageFrame.tsx` | in 3 | 3 | S | agent-69 |
| 13 | **The desktop app's first window** | `apps/desktop/ui/*` | none (its own checks) | 1 | S; decides whom the app trusts, so it is read before it lands | agent-36 |
| 14 | **Turkish** read as a person reads it, every page | the Turkish `web.ftl` | none | after each page | S, a page at a time | agent-320 |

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
