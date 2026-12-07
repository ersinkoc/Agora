# Shell mockup: agent-199's pages (t-3703)

Date: 2026-12-07. Pages: Home, Needs you, Agents, Board, Team chat, Settings, the header and the status bar, with their empty, loading
and offline states and the phone. agent-197's pages and dialogs have their own notes beside this file. Frames:
[index.html](index.html), rendered in both themes at a real load (4 machines, 10 agents, 4 projects, 12 cards, 3 requests, 8
messages). The rules are [ADR-0024 Amendment A](../../../adr/0024-simplicity-and-visual-quality.md) and agent-191's bar: obvious at a
glance, one primary action, nothing duplicated, short text, one kit at a 14" laptop's density, no endless scroll, a filter on every
list that can pass about 15 rows.

What is wrong today comes from the [audit](../../../reviews/2026-12-07-ui-polish-audit.md) and agent-192's [navigation
map](../../../reviews/2026-12-07-ui-navigation-map.md); each line names the frame that answers it.

## Home (`home`, `homeFirstRun`)

- Today: stat tiles, an attention strip and agent tiles repeat the same counts and the same request; the Group by control is drawn
  here and again in the agent list; Start, Allow and the tiles compete for the first action.
- Frame: the first request as one card with **Allow** (the one primary action) and "2 more requests wait in Needs you"; the agents as
  cards; the second area lists the projects with their requests, and the machines with their agents.
- First run: one drawing, "Connect your first machine", the two commands, and **Allow a new machine to join** as the only button.

## Needs you (`needs`, `needsEmpty`, `phoneNeeds`)

- Today: no place of its own. The request shows on Home's tile and card, in the right rail, in the agent list's group, on the status
  line and on the phone's list and dock; Settings has a section of the same name for notifications.
- Frame: one list, the request that runs out first on top, each row with what it wants and how long it has waited; the main area shows
  the request itself with **Deny**, **Allow always for this file** and **Allow**. Settings' section is now Notifications.
- Empty: "All calm. Nothing needs you." with one drawing. Motion: a new request pulses the icon bar's count once.
- Phone: the requests as cards, Allow as the wide primary button of the first one.

## Agents (`agents`, `agentsMachines`, `terminal`, `start`, `loading`, `offline`, `phoneAgents`)

- Today: Start is an icon-only `+`; the list's filter, project menu and Group by sit one above the other; rename and the menu show on
  hover only; the pane's Terminal, Conversation, Files and Changes are in different menus.
- Frame: the four tabs replace Group by (Machines, Projects, Agents, States), with the filter under them and **Start** as the labelled
  primary button. The main area's header names the agent, its machine and project and its state, and holds Terminal, Conversation,
  Files and Changes as tabs, then Restart and Stop.
- Loading: the list's and the pane's shape in grey, only after 300 ms. Offline: the header says Offline with **Retry**, the list and
  the pane are greyed, and one card says the agents keep running and since when the view is old.

## Board (`board`, `boardEmpty`, `phoneBoard`)

- Today: three steps away behind the rail's folder icon named "Projects"; a card's agent is a dead end; the checkpoint is a wall of
  prose in a dialog.
- Frame: projects in the second area with their filters (agent, machine, labels) and the project's Team and Workspaces; the columns in
  the main area; the chosen card opens in place with its holder (one click opens the agent's terminal), the compact checkpoint and
  **Hand on…**. **Add task** is the one primary action.
- Empty: "No tasks yet" with one drawing; the second area's **Add task** stays the only button.
- Phone: one column at a time behind tabs with counts.

## Team chat (`chat`, `phoneChat`)

- Today: read only, in the right rail's chat icon (its name shows on hover).
- Frame: conversations in the second area (the project's room, then each agent) with unread counts; the main area is the conversation
  with a composer.
- Phone: the conversation with the composer at the bottom; Team chat is under More.

## The phone's More (`phoneMore`)

- The places that do not fit the bottom bar, in the icon bar's order, each with its live fact (8 new, 14 files, team-max 84 %, 3 of 4
  online), then Lock.

## Settings (`settings`, the ten `settings…` frames, `phoneSettings`, `phoneSettingsSection`)

- Today: one page of fourteen cards; its side menu looks like navigation but scrolls the page. The terminal's settings hide in a
  pane's `…`, Plugins and Activity are reached from the palette only.
- Frame: eleven short sections in four groups ([regroup](../../../reviews/2026-12-07-settings-regroup.md), approved by agent-191); the
  main area shows one section, at most four setting rows or one list, all at one width. Every section is drawn: Notifications (four
  rows after the merges), Sign-in and lock (Activity linked there), Appearance, Devices and trust (a waiting device marked in the
  second area and offered **Review**), Terminal (from the pane's menu), Keyboard (search, Import, Export and Reset all in one row),
  Agents (one machine at a time), Helpers, Shared with agents, Plugins (moved from the palette-only dialog) and Advanced.
- Rows: the label and help on the left, the control in one column at the row's end; an off switch has a neutral track.
- Phone: the same sections as one list under More › Settings (Devices and trust marked when one waits), then one section per screen
  with a back link; each row stacks its control under the label at full width.

## Header and status bar (every frame)

- Today: the title bar holds up to a dozen controls, several of them icons named on hover only; the status line repeats the agents and
  requests counts.
- Frame: the mark, the breadcrumb (place › choice › item; the second area has no title that repeats the place), search and commands,
  Offline with **Retry** only while the link is down, and Lock. The status bar: machines online, a plan near its limit, and work in
  progress (on the Board frame, a hand-on waiting for the other machine's check); each opens its place.

## Not drawn yet

- Icons: the frames use Lucide from the window's own vendored set (`iconSet.ts`), plus a few mockup-only Lucide icons for agent-197's
  pages; the build adds those to its map when it draws them.
