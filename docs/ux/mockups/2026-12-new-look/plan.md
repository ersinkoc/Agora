# The new window, built in slices

A proposal (t-15602). Nothing here starts before the maintainer has chosen the pictures. Sizes are a guess from the files' lengths:
S is one file or two, M a page, L a page with its own state.

## Rules that keep two agents out of one file

1. **A page owns its files.** The table names them. Another page's file is changed only by its owner, on a request.
2. **`design/app.css` (2,317 lines) and `phone/phone.css` belong to nobody's page.** Every slice writes its styles in a file of its own
   beside the page (as `usage.css` and `settings.css` do today) and takes its old rules out of `app.css` in its last commit, after a
   lease on it.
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

## Not settled

- The places: ADR-0024 Amendment C says at most six; the bar shows more. Slice 2 waits for that word.
- The bundles: the drawing's cost is not measured. Slice 1 measures the kit first, before any page uses it.
- `components/StartAgent.tsx` and `SettingsScreens.tsx` are also used by the gallery and by `DevicePage.tsx`; their owners keep the
  exported names.
