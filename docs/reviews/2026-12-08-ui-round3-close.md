# UI round 3, close: the gap audit again, on main after the round (t-4352)

Date: 2026-12-08. By agent-113 for agent-191. Same method as mac/agent-67's opening audit
([2026-12-08-ui-round3-gaps.md](2026-12-08-ui-round3-gaps.md), t-4232):
- **Window:** the web app's demo window, served by its Vite dev server, which keeps the demo data at every address (so the phone's
  Needs you and Agents open as with a hub).
- **Frames:** [index.html](../ux/mockups/2026-12-shell/index.html) and
  [notes-199.md](../ux/mockups/2026-12-shell/notes-199.md).
- **Code:** `main` at 8e608bcfc, after t-4238, t-4239, t-4240, t-4241, t-4242, t-4267, t-4268 (both slices), t-4269, t-4270 and
  t-4304.
- **Not in it:** t-4271 (Needs you shows the request whole) was still in review at the first pass; Needs you was re-shot on
  70e65fea9 once it landed (gap 7).
- **Shots:** Chromium at 1440 px in both themes and 1280 px dark; WebKit (Playwright's, the desktop app's engine on macOS) at 1440 px
  dark; the phone at 390 × 844.
- **Files:** in [`docs/screenshots/ui-round3-close-2026-12-08/`](../screenshots/ui-round3-close-2026-12-08/),
  `now-<engine>-<place>-<width>-<theme>.png` or `now-chromium-phone-<tab>-dark.png`, next to `frame-<frame>-dark.png`.

The demo has no hub, so Lock, Settings' Security group and Team chat's composer are not in the shots (as in t-4232). WebKit draws
what Chromium draws. The one difference seen is the native look of Home's "Every model" select, which is not a gap.

## What now matches the frames

- **Home:** the first request once, with Allow and "N more in Needs you"; no stat tiles and no Group by; a failed agent as one line;
  a low disk as one quiet line under the agents (t-4241).
- **Agents list:** a project's name is never cut to two letters, a request is listed once, and each card says one plain fact (t-4238).
- **Right sidebar:**
  - It stays open by default (the maintainer's ask) and never repeats the request the main area shows; with nothing else waiting it
    says "Nothing else waits." (t-4267).
  - Open or folded is kept per place (t-4267).
- **Top bar and crumbs:** the top bar no longer repeats the icon bar's places (t-4268), the second area has no title that repeats the
  place, and the crumb goes past the place.
- **Board:** opens on a project's columns, with the Show group folded beside the projects and the Team and Workspaces rows (t-4270,
  t-4304).
- **Agent pane:** its head is one info line, and a tab never cuts the name (t-4239).
- **Team chat:** tags wrap and the To menu is the window's own (t-4240).
- **Phone:** the bottom bar is Home, Needs you, Agents, Board and More, and Home starts with the request once (t-4269).
- **Unchanged from t-4232 and still right:** Settings' sections, the status bar's facts, Loading and Offline.

## What is still off, ranked

Ranked by what a person notices first. Size: S ≤ 1 h, M 1–2 h, L more (split it).

1. **Board: the columns do not use the width, and their cards cut the task's title** (M). Shots: `now-chromium-board-1440-*`,
   `frame-board-dark`. Today at 1440 px:
   - The four columns are about 160 px each and leave a third of the main area empty.
   - A title is cut after two lines ("Keep the session cookie across a…").
   - The main area still has its own sort (Added, Newest, A–Z) and grouping (Column, Agent, Machine) row.
   - There is no **Add task**, and no "12 tasks" beside the project's name.
   - A project row in the second area says "5 ●2" where the frame says "12 tasks · 4 doing".

   Frame: the columns share the width, a title shows whole, and Add task sits in the second area's head. Sort and grouping live in
   the folded Show group.
2. **Home's agents are grouped boxes, not the frame's grid of short cards** (M). Shots: `now-chromium-home-1440-*`,
   `frame-home-dark`. Today:
   - The agents are grouped by project, each group with its name, a same-project chip, "Open on …" and the "Agents on 2 machines
     have changes" note.
   - The cards come two to a row, each with a terminal-like box, and up to five tags and the time.

   Frame:
   - A head "Home · 10 agents on 4 machines · 3 need you".
   - One grid of three cards a row, each the agent, its state pill, one line of what it does, and two tags (machine, project).
   - The request card offers Review beside Deny and Allow.
   - No "N Jump to the next agent" hint (its key stays in the palette and Keyboard).
3. **The agent pane's tools are icons in a strip, not the frame's named buttons** (M). Shots: `now-chromium-agents-1440-*`,
   `frame-agents-dark`. Frame: one head card holding the agent, its machine and project and its state, then **Terminal**,
   **Conversation**, **Files**, **Changes**, **Restart** and **Stop** as named buttons, with the terminal framed below. Today
   (after t-4239): a tab strip, one info line, and the four tools as icons at the bar's end. Restart and Stop are only in ⋯.
4. **Team chat is a list of messages, not rooms** (L, split it). Shots: `now-chromium-chat-1440-*`, `frame-chat-dark`.
   - **Second area:** the frame has rooms per project ("Everyone · shop-api, 8 new"), then each conversation between agents and each
     task's conversation. Today: All messages, then one row per agent.
   - **Main area:** the frame has a head (the room, "5 agents and you") and the messages in one framed list, with the composer under
     it. Today: no head. The composer shows only with a hub (not shot).
5. **The phone's Board is the side panel's project list, not a project's tasks** (M). Shot: `now-chromium-phone-board-dark`, frame
   `frame-phoneBoard-dark`.
   - **Today:** the bottom bar's Board opens a screen titled "Projects", with Back, and the demo shows "No projects yet" there while
     the desktop Board has tasks.
   - **Frame:** the project and **Add task**, its columns as tabs with counts ("Backlog 4 · Doing 4 …"), then the column's tasks
     with their holder.
   - **Title:** the bar says Board; the screen should say it too.
6. **The phone's Agents is grouped by machine with large rows** (S–M). Shots: `now-chromium-phone-agents-dark`,
   `frame-phoneAgents-dark`. Frame: the same four groupings as the desktop list (Machines, Projects, Agents, States), a filter, then
   short rows (avatar, name, what it does · machine, the state's dot). Today it is the machine list of the phone's Home, with state
   pills.
   - **Top bar:** the frame's phone top bar has a search button (today Search is only in More).
7. **Needs you: the request is whole now (t-4271), its head and diff are not** (S). Shots: `now-chromium-needs-after-t4271-1440-*`
   (70e65fea9, re-shot after t-4271 landed; `now-chromium-needs-1440-*` are from before it), `frame-needs-dark`.
   - **Done by t-4271:** the main area draws the chosen request's full card (else the one that expires first), the crumb names it, and
     each row says how long it waited.
   - **Still off:** the frame heads the main area with the ask as a title and who, where and when beside it, then shows the change
     itself (the file and its diff) above Deny, Allow always and Allow. Today the card holds the ask as one line (`Edit src/auth.rs ·
     +12 −3`).
   - **Second area:** the frame's rows carry the agent's avatar and its state's dot; today a bell icon.
8. **The Office at 1280 px with both sidebars** (S). Shot: `now-chromium-office-1280-dark`.
   - **Building tags:** they still lay over each other (Build server over Windows PC) in the shots. t-4340 (8904cfdce, the tags keep
     6 px clear of each other) landed after them; recheck on it.
   - **Just now:** its route names are cut to a letter or two ("c… · a… → wr… · ro…").

   At this width the routes could say the two agents' colour words only, or wrap to two lines.
9. **The Agents list orders stopped projects first and keeps a long note** (S). Shot: `now-chromium-agents-1440-dark`.
   - **Order:** projects whose agents all stopped ("web 0", "api 0") come above the projects with working agents. The frame lists
     the working ones first.
   - **Note:** "Agents on 2 machines have changes in this project…" takes three lines in a 288 px list; the frame has none. As in
     the list's group head (t-4238), it could become a mark with its words in a tooltip.

Not counted as gaps (decided):
- **Right sidebar:** the frame has none, but it stays open by default at the maintainer's ask (t-3974). It no longer repeats the
  request (t-4267).
- **Top bar:** Tools, the theme, More and the sidebar switch stay (t-3974, t-4268); the frame has only Lock.

## Proposed cards for round 4

| # | Card | Size | From |
| --- | --- | --- | --- |
| 1 | Board: columns share the width, whole titles, Add task in the head, "N tasks · M doing" rows, sort and grouping only in Show | M | gap 1 |
| 2 | Home: one grid of short agent cards with a "Home · N agents on M machines · K need you" head; Review on the request | M | gap 2 |
| 3 | Agent pane: one head card with named Terminal, Conversation, Files, Changes, Restart and Stop | M | gap 3 |
| 4 | Team chat, part 1: rooms per project and the conversations in the second area | M | gap 4 |
| 5 | Team chat, part 2: the room's head and the framed message list with the composer under it | M | gap 4 |
| 6 | Phone Board: a project's tasks, columns as tabs with counts, Add task; titled Board | M | gap 5 |
| 7 | Phone Agents: the list's groupings and filter, short rows; Search in the phone's top bar | S–M | gap 6 |
| 8 | Needs you: the ask as the main area's title with who, where and when; the change (file and diff) in the card; avatar and dot in the rows | S | gap 7 |
| 9 | Office at 1280 px: route names that fit; building tags that do not overlap | S | gap 8 |
| 10 | Agents list: working projects first; the changes note as a mark with its tooltip | S | gap 9 |
