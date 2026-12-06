# UI polish round: the window's navigation map, checked against the code (t-3703, part B detail)

Date: 2026-12-07. Author: blackview/agent-192, for agent-199's [audit](2026-12-07-ui-polish-audit.md), agent-191 and the maintainer.
Status: **draft**. Docs only: nothing here changes the product, and nothing is built before the 0.3.58 tag.

Read from the window's code at `main` 7a6c630da: `components/Console.tsx` (title bar, Tools menu, status line), `HeaderLinks.tsx`,
`ThemePicker.tsx`, `Explorer.tsx` and `SidebarProjects.tsx` (the agent list), `CloseAgent.tsx` (the agent's `…`), `rail.ts` and
`Inspector.tsx` (the right rail), `FleetConsole.tsx` (Home), `BoardView.tsx` (a project's board), `TeamChat.tsx`, `layout/panels.ts`,
`layout/Workspace.tsx` and `LayoutMenu.tsx` (panes), `keys/commands.ts` and `net/paletteExtras.ts` (the palette and the keys),
`pages/DevicePage.tsx` (Settings), `phone/Phone.tsx` and `phone/nav.ts`, and the English words in `locales/en/web.ftl`. Nothing here
was clicked through yet: part 2's browser slot confirms it on the live window.

Marks used below:

- **H**: the name shows only on hover (an icon button).
- **M**: hidden in a menu (`…`, ▾) or behind a hover-only button.
- **P**: reached only through the palette (Ctrl K) or a key.
- **D**: the same thing is reachable from somewhere else. Where it is listed under "Same thing, several places".
- **X**: a dead end. The person arrives and cannot do the obvious next thing.

## 1. Corrections to part A and part B

Checked claim by claim. Every other statement in parts A and B matches the code.

| Claim in the audit | What the code says | Change |
| --- | --- | --- |
| B, title bar: "the theme picker (three icons ✱)" | One icon button, **Choose theme** (palette icon, `ThemePicker.tsx:34`). It opens a dialog with the colour scheme (system / light / dark), which schemes to show, and the theme cards. | "the theme picker (one icon, **Choose theme** ✱, opens a dialog)". Job 12's count is 1 click to the dialog. |
| A job 8 and B dead ends: Usage is "absent until there is data, so a new person cannot learn where it lives" | Only the **rail** hides Usage without data (`rail.ts:20`). **Tools ▾ → Usage** and the palette's **Usage** (`panel.usage`) are always offered (`GLOBAL_PANEL_COMMANDS`, `layout/panels.ts:82`). | Usage is not a dead end: it is offered in two places and missing from the third. The finding becomes "the rail item comes and goes", which still hurts: a place that moves is hard to learn. |
| B, agent list: "per-row `…` ✱ (Rename, Close agent, sounds)" | The row's `…` holds **Copy last reply** (where it can be read), **Mute this agent's sounds** (only while sounds are on) and **Close agent** (`CloseAgent.tsx:16`). **Rename** is a pencil shown on hover or focus (always shown on a touch screen), or **F2** on the row (`Explorer.tsx:192`). | Rename is H/M plus a key, not in the `…`. |
| B duplicates: the two grouping controls "do not follow each other" | They are one preference: Home and the agent list both read `useGroupBy` and write `saveGroupBy` (`net/fleetPrefs.ts:26`, "one choice: both follow it"). | The duplicate is the control drawn twice, not two settings that drift. Keep it under "Same thing, several places" and drop "do not follow each other". |
| A job 13: "Map" vs "Office" | There are three names, not two: the title-bar icon says **Map and 3D Office**, the pane and Tools say **Map**, and the phone's Tools says **3D Office**. | Name all three. |
| A job 1, D 1: Needs you shown up to six times | Confirmed, and there is a seventh use of the name: Settings has a section called **Needs you** (`attention-settings-title`), which holds the notification settings, not the requests. | Add the Settings section to the duplicate list. |

Confirmed red jobs (the code says the same as the audit):

- Job 4: the rail's board item and the panel title use `board-title` = **Projects** (`rail.ts:18`). The dialog's first tab is
  **Tasks**.
- Job 5: **Add task** is drawn only when `board.shared && api?.edit` (`BoardView.tsx:302`). A machine's own board never has it.
- Job 7: `TeamChat.tsx` lists and opens messages and has no composer.
- Job 15: from a card, the task's navigation offers its conversation, files and history (`Console.tsx`, `taskNavigation`), never the
  terminal. The holder chip opens nothing.
- Job 14: **Close agent** is only in the `…` (row, pane, phone), and there is no word "Stop".

## 2. The map, place by place

### Title bar (desktop), left to right

| Item | Reached | Opens | Marks |
| --- | --- | --- | --- |
| `A` mark | — | nothing (decoration) | |
| **Home** (page title) | — | nothing: it is a heading, not a link | |
| Show the agent list (panel icon) | only while the list is hidden; also Ctrl B | the agent list | H |
| **Search or run a command** | click, Ctrl K / ⌘K / Ctrl Shift K | the palette | |
| Offline / Connecting chip, **Retry** | while the link is not live | retries the link | |
| **Preview** | only while a preview exists | the Preview pane | D (Tools, tab `+`, palette) |
| **Tools ▾** | click | **Open the terminal beside**, **Open Changes beside**, **Open Files beside**, **Open the File manager beside**, then **Needs you**, **Projects**, **Team chat**, **Usage**, **Map** | M, D (rail, palette) |
| **Layout** ▾ | click | presets, Save / Save as / Rename / Delete, Import / Export, Reset, Maximize / Restore | M |
| **Choose theme** (palette icon) | click | the theme dialog | H |
| **Map and 3D Office** (map icon) | click | the Map pane with its 3D Office over the window | H, D (Tools → Map, palette) |
| **Settings** (gear) | click | the Settings page | H, D (palette, phone bar) |
| **Machines** (stack) | click | the Machines page | H, D (status line, Home tile, palette) |
| **Lock** | only with a screen password | locks the window | D (palette) |

### Left: the agent list (**Agents**, Ctrl B)

| Item | Reached | Marks |
| --- | --- | --- |
| Filter field (**Filter by agent, machine or project**) | always | |
| **All projects** ▾ (a project filter for the list only) | always | D (Home's project grouping, palette's project entries) |
| **Group by** Machine / Project / Agent / State | always | D (Home draws the same control, one preference) |
| A **Needs you** group at the top | when something waits | D (six other places, section 1) |
| Agent row: click opens or focuses its pane | always | |
| Agent row pencil (**Rename**) | hover or focus; F2 | H, M |
| Agent row `…`: **Copy last reply**, **Mute this agent's sounds**, **Close agent** | hover or focus | M |
| Machine group header: **Start an agent on ⟨machine⟩** (`+`) | hover or focus, online machines only (always on a touch screen) | H, M, D (Start window, phone **Start**) |
| Project row `+` (start here; key **A** on a focused row) | hover | H, M |
| Project row `…`: **Colour**, **Plan limits…**, **Remove from list** | hover | M; **Plan limits…** is reached nowhere else |
| **Pinned** / **Recent** / **Other agents** sections (projects) | each when it has rows | |
| **Closed** (with **Clear closed**) and **Stopped when the machine shut down** (Start again / Resume) | when there are such agents | |
| **Add a project** | foot of the list | |

### Centre: panes

| Item | Reached | Marks |
| --- | --- | --- |
| **Fleet** tab (Home) | the window's first tab | three names for one place: Home, Fleet, "Go to Home" |
| Agent pane (terminal or conversation), its `…` (as the row's) | open an agent | M |
| Tool panes: Terminal, Changes, Files, File manager | Tools ▾, tab `+`, palette | D |
| Global panes: Needs you, Projects (board), Team chat, Usage, Preview, Map | Tools ▾, tab `+`, rail, palette | D |
| **Theme** pane (the theme editor) | palette **Edit theme**, Settings → Appearance | P/D |
| Tab group `+` | click | **Start an agent**, **New terminal**, then the Tools list (with Preview) | M, D |
| Pane menu: Maximize, Split right / down, Close pane, Take out of the tabs, Swap with…, what it follows (**What needs you next** / **The agent selected in the list** / one agent) | the pane's menu | M |
| Alt 1…9 | the tabs of the focused group | |

### Right: the rail (icons only, Alt Shift 1…5)

| Item | Badge | Marks |
| --- | --- | --- |
| **Needs you** (bell) | count | H, D |
| **Changes** (diff) | changed agents | H, D (Tools, pane) |
| **Projects** (folder) = the boards | none | H, D (Tools, phone Tools); the word is wrong for a board (job 4) |
| **Team chat** (chat) | unread | H, D (Tools, phone Tools), X (read only) |
| **Usage** (gauge) | none; shown only with data | H, D (Tools, palette), moves (section 1) |

A project in the rail's **Projects** opens the board dialog: **Tasks**, **Team** (when the project has roles), **Workspaces**,
**GitHub** (a shared board with GitHub only), **Board settings** (a shared board with Review and notices or pick-up only). A card's
**Details** shows the checkpoint, **Hand on at checkpoint…**, where it could go and its history. A machine's own board has no
**Add task** (X).

### Status line

**N machines online** (link to Machines, D), **N agents** (not a link), **N needs you** (opens the rail's Needs you, D), plugin
items, and the public-reach notice.

### Pages (they replace the window)

| Page | Reached | Marks |
| --- | --- | --- |
| Settings `#/device` (or `#/settings`). Sections: **This device**: Name and fingerprint, Appearance, Keyboard, Needs you, Sounds, App notifications (in the app only), Passkey, Screen password, Where you're signed in, Your other devices. **My machines**: Machines, Agents, Helper, Shared with agents | gear, phone bar, palette (**Settings**, **Keyboard settings**) | H on desktop |
| Machines `#/machines`, one machine `#/machines/<id>` | stack icon, status line, Home's machines tile, palette (each machine by name) | H on desktop, D |
| Activity `#/audit` | palette only (**Activity**) | **P** |
| Gallery `#/catalog` (themes, plugins) | Settings → Appearance → **Open the gallery**, palette | |

### Dialogs

The Start window (machine, folder, kind), the board dialog and a card's Details, the diff, files and history dialogs, the theme
dialog, **Plugins** (palette only, **P**), **Allow a new machine to join** (palette, Machines page), Plan limits (project row `…`
only, M), Close agent's confirm.

### Palette (Ctrl K)

Commands from `keys/commands.ts`, plus each machine and project by name. Reached **only** here (**P**):

- **Activity**
- **Plugins**
- **Start Helper** (the person's ready agent)
- **Open in safe mode** (also its fixed key Ctrl Alt Shift S)
- **Turn sounds on or off** (also Settings → Sounds)
- the language choice (also Settings → Appearance)
- the layout presets by name (also Layout ▾)

### Keys

Ctrl K palette, **N** next that needs you, Ctrl B the agent list, Alt 1…9 a tab, Alt Shift 1…5 the rail, F2 rename the focused row,
**A** start on the focused project row, Ctrl Alt Shift S safe mode. Every other command has no key until the person gives it one
(Settings → Keyboard).

### Phone

- Top: `A`, **Home**, **Choose theme**, Lock.
- Bottom bar: **Search**, **Start** (primary), **Machines**, **Settings**, **Tools** (Preview, Projects, Team chat, Usage,
  **3D Office**).
- Home: Needs you, then the machines with their agents.
- The Needs-you dock at the bottom.
- An agent screen: Back, Next, its `…`, Terminal / Conversation / Files / Changes.

### Same thing, several places

| Thing | Places (desktop) | Names used |
| --- | --- | --- |
| What needs you | Home's tile, Home's section, the rail, the bell badge, the status line, the agent list's group (phone: list and dock) | Needs you; also a Settings section for its notifications |
| The board | rail, Tools, tab `+`, palette (each project), phone Tools | **Projects**, then **Tasks** inside |
| Usage and plan limits | rail (with data only), Tools, palette; per project only the row `…` | **Usage**, **Plan limits…**, "route" inside |
| Machines | title-bar icon, status line, Home tile, palette, phone bar | Machines, "Show my machines" (palette) |
| Home | title, the Fleet tab, palette | **Home**, **Fleet**, **Go to Home** |
| The Office | title-bar icon, Tools, pane, phone Tools | **Map and 3D Office**, **Map**, **3D Office** |
| Start an agent | the list's machine `+`, project `+`, tab `+`, palette, Home's empty state, phone **Start** | Start an agent, Start an agent on ⟨machine⟩, Start |
| Grouping | agent list and Home (one preference) | Group by |
| Files | Tools (**Files**, **File manager**), tab `+`, a card's Details, the files dialog | two names for two panels |

### Dead ends

A machine's own board (no **Add task**). Team chat (read, never answer). A card's holder (no way to its terminal). A project's plan
limits are reached from a hover-only `…` only, and the panel they open names agents by id.

## 3. Where each place goes in the maintainer's shell

The maintainer's model (2026-12-07, through agent-191):

1. An **icon menu**: one column of places.
2. A **second area** whose content belongs to the place. For **Agents** it has the tabs **Machines | Projects | Agents | States**, and
   **Settings** lives there too.
3. The **main area**.

The four Agents tabs are exactly today's four **Group by** choices, so the grouping control becomes the tabs. The table gives every current place a home among
agent-199's mockup places: Home, Needs you, Agents, Board, Team chat, Changes, Usage, Office and Settings. The maintainer decides.

| Today | Icon menu place | Second area | Main area |
| --- | --- | --- | --- |
| **Home** title, **Fleet** tab, Go to Home | **Home** | none, or the filter chips (Needs you, Working, Finished, Failed) | Home (stat tiles, the queue, the machines) |
| Agent list (filter, All projects, Group by, rows, Closed, Stopped) | **Agents** | tabs **Machines \| Projects \| Agents \| States**, with the filter on top and Closed / Stopped at the foot of each tab | the agent's pane(s) |
| Machines page `#/machines/<id>` | **Agents** | **Machines** tab: a machine row selects it | the machine (today's machine page, no longer a separate page) |
| Project rows, **Add a project**, the row `+` and `…` (Colour, Plan limits…, Remove) | **Agents** | **Projects** tab: the selected row shows its actions as words, not on hover | the project: its board (below) |
| Rail **Projects**, Tools → Projects, phone Tools → Projects (the boards) | **Board** | the projects with open-task counts | the board as a page with **Tasks**, **Team**, **Workspaces**, **GitHub**, **Board settings** (no longer a dialog) |
| Rail **Needs you**, Home's queue, the status line's count, the list's group | **Needs you** (count on the icon) | the requests, soonest first | the agent that asks |
| Rail **Changes**, Tools → Changes | **Changes** (count) | agents with changes | the Changes pane / the diff |
| Rail **Team chat** | **Team chat** (unread) | conversations | the messages, with a composer (job 7) |
| Rail **Usage**, Tools → Usage, project `…` → **Plan limits…** | **Usage** | tabs **Accounts \| Projects** | the meters; a project's plans |
| Title-bar map icon, Tools → Map, phone **3D Office** | **Office** | the floors or machines | the 3D Office |
| Settings page (gear) | **Settings** | today's section list (This device, My machines) | the section |
| Activity `#/audit` (palette only) | **Settings** | **Activity** at the foot of the section list (proposed) | the activity log |
| Plugins dialog (palette only), Gallery | **Settings** | **Appearance**: themes, **Plugins**, **Open the gallery** | the section or the gallery |
| **Choose theme** (title bar) | **Settings › Appearance**; a title-bar shortcut may stay | | |
| **Tools ▾** open X beside | not a place | | the agent's header actions in the main area (Terminal, Changes, Files, File manager) |
| **Layout ▾**, the tab `+`, pane menus | not a place | | stay with the panes |
| **Preview** chip | not a place | | a pane, offered while a preview exists |
| **Lock** | foot of the icon menu | | |
| Search / palette | stays in the title bar | | |
| Status line | stays; counts only, each a link to its place | | |
| Phone bottom bar | the same places in the same order: **Home**, **Needs you**, **Agents**, **Board**, **More** (the rest, in the icon menu's order) | | |

What this closes:

- **H and M**: every hover-only name becomes a labelled place or a tab.
- **P**: Activity and Plugins get a place in Settings.
- **D**: each thing has one place, and the others become counts or links to it.
- **Pages that replace the window**: Machines, Settings and Activity become places inside the shell.

It does not close the three **X** dead ends. Those are features (Add task on a machine's own board, a Team chat composer, the holder
chip as a link to the agent's header).

## 4. Questions for the mockups

1. **Board** and **Agents › Projects** both list projects. agent-199's mockup has both places. One way to keep them from being two
   project lists: **Agents › Projects** shows a project's agents with an **Open its board** link, and **Board** shows its cards.
2. Does **Needs you** stay a place when Home's queue already leads with it? The maintainer's standing note asks for a better Needs-you
   area, and a place with a count answers "where", while Home stays the overview.
3. The Settings section called **Needs you** (notifications) needs another name, such as **Alerts**, so that only one place is
   called Needs you.
