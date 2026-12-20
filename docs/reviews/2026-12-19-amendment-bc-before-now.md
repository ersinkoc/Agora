# Amendments B and C of ADR-0024: what was broken or lost since 2026-12-17

The maintainer's rule (2026-12-19, relayed by agent-224, t-11613):

- Removing a true duplicate, the same content in several places, is fine.
- Breaking something, or making it harder to reach, is not.

So each row says whether the thing is still reachable **as easily** as before, what is **broken or lost**, and the **fix**. "Clicks"
counts from any place in the window with the mouse. Read from the commits on main, 2026-12-17 to 2026-12-19 (up to 30eabd516).

## 1. Broken or lost, with a fix each

| # | Before 12-17 | Now | As easy? | Broken / lost | Fix | Slice (commit) |
|---|---|---|---|---|---|---|
| L1 | Right sidebar, 6 subjects beside any place: **Needs you, Changes, Projects, Team chat, Clipboard, Usage** (Alt+Shift+1…6) | Needs you and Clipboard only; Alt+Shift+3…6 open nothing | **No** | A glance at Changes, Projects, Team chat or Usage **beside** the work: the places replace the main area, and the panes are only in Agents. Changes has no place of its own any more (see L4) | Restore all six on their old keys. Each is the only beside-any-place view of its subject, so none is a pure duplicate (t-11613, this change) | C S5b (dcbdf266d), code removed in 83e2cb95f |
| L2 | Pane subjects in Show…, the pane chooser, the + menu, Tools ▾ and the palette: **Overview, Needs you, Projects, Team chat, Usage, Map, theme editor** | Only Preview; a saved pane of one shows "moved" | **No** | Two things side by side, for example Team chat beside a terminal, and saved layouts that held such a pane | Every subject is a pane again, and saved panes draw again (agent-58, t-11609) | C S5a (325752a98) |
| L3 | **Needs you place**: every request as a full card in one list | Home's list: Needs you, Review, Unread messages and Overview, one request shown whole at a time | Partly: one request in 1 click, as before | **All requests at once**, as full cards on one page | Q1 yes: Home's Needs you group opens a page of every request as a full card (t-11691) | C S5c (b2eb572a3) |
| L4 | **Changes place**: the projects with changed folders, then the changes | A tab: Projects → All projects (or a project) → Changes | **No**: 1 click before, 2–3 now | Nothing is gone, but it takes more clicks | With L1, the sidebar's Changes is 1 click beside any place. Q2 no: stays a tab | C S4 (8208b2d94) |
| L5 | Team chat's list: **To me, From me, Needs a reply, Activity** rows, and the raw **#project / #team** rows | Chips above the messages (All, To me, From me, Needs a reply), a Show activity switch, and "Everyone in <project>" | Yes, 1 click (a chip) | The raw channel rows, which were the same messages as the project's room: a duplicate | None needed; Q3 no | C t-11057 (ce51384c7) |
| L6 | **Phone Usage**: each machine's CPU, memory and disk, three stat tiles, rows per machine and project | The window's All plans; the machine figures are under More → Machines | Yes, 2 taps, in Machines | The project rows' tokens are now under "tokens by project"; nothing is lost | None needed; Q4 no | B S6 (a1d299f6f) |
| L7 | Home: the right sidebar **open** | Folded to its rail when its Needs you would only say "Nothing else waits"; the person's own choice wins | 1 click more, once | Nothing is lost | Q5 yes: Home's sidebar starts open again; the person's own choice still wins (t-11691) | B K5 (5145a4625); C S5c |
| L8 | Board: a **Show** toggle, and a strip of project views with More ▾ | Filter chips, and tabs: Overview, Tasks, Flow, Team, Workspaces, Changes, GitHub, Project settings | Yes | **Broken:** the opt-in `e2e-specialist-picker` looked for the old strip and times out at 1280 px (a test, not the window) | t-11606: the script uses the Team tab | C S4 (8208b2d94) |
| L9 | The **old frame** (`agora.shell=off`): the classic layout with its own rail, header menus and a theme button in the bar | Gone: the window shell only | **No**, for anyone who used `agora.shell=off` | The whole classic layout | Planned by the ADR as S6 ("the old frame gone"). Q6 no: it stays gone | S6 (83e2cb95f, t-11054) |
| L10 | Phone **theme editor** screen (#/theme) | Settings → Appearance → editor row | Yes, 2–3 taps | Nothing is lost | None | S6 (83e2cb95f) |

## 2. Moved, renamed or new: nothing lost

| # | Before | Now | Slice (commit) |
|---|---|---|---|
| M1 | The words Board / Pano, Office / 3D Office, Fleet | Projects / Projeler, Map / Harita (3D is a switch), Overview; message keys unchanged | C S1 (34703ac47) |
| M2 | The addresses #/needs, #/approvals/<id>, #/board, #/changes, #/usage, #/office, #/messages | All still land in their new place. New: #/home, #/projects, #/agents, #/chat, #/machines/<id>/<tab> | C S1, S2b, S3 |
| M3 | Back, Forward and reload went to #/ | Every place and item has its address | C S2b (b812e6e0e) |
| M4 | A Machines page, a Manage page per machine, and Settings → Machines | One Machines place, with All machines (Health, Plans, Map) and per machine Overview, Updates, Permissions, Settings. #/settings/machines lands there; the phone keeps its page | C S3 (e10be59ae) |
| M5 | A project opened on its tasks | It opens on Overview (Needs you and Review tiles, agents, tasks, changes, tokens); Tasks is a tab | C S4 |
| M6 | Projects as a plain list | Chips All / Mine, a summary line, a waits-for-you count, Quiet and Removed groups | C S4 |
| M7 | — | Home's Review and Unread messages groups (new) | C S5c |
| M8 | Home's tiles as one block | Grouped by Working, Finished or failed, Stopped or idle, with counts | B K6 (33a6a41ba) |
| M9 | The desktop app's connect screen | The window's look and words, Cancel, a busy-port notice, Help with the manual and release notes | B S8 (abfccdd59) |
| M10 | The look | Font, greys, lines, motion, state rings, one card tone, no uppercase labels, framed cards; the features are the same | B (b7b7f56bd … dd01b97dd) |
| M11 | Settings as one list | Grouped by This window / You / Your Agora, each section with Applies to; the catalogs and the audit log open inside the window | S6 (83e2cb95f) |

## 3. Not landed, held until this table is read

| Slice | Would remove | State |
|---|---|---|
| C S7a, the phone's bottom bar (agent-62) | Needs you and More as bar tabs | Reworked so nothing gets harder: Home keeps the count and lists every request at its top (1 tap); More is ⋯ in every bar place's header (1 tap) and keeps Clipboard, Preview and Start. Lands only after the leader's OK |
| C S3's next step (agent-272) | The Usage and Map icons in the icon bar | Cancelled |
| C S7b, a project's tabs on the phone (agent-62) | The project's More menu (GitHub, Project settings) | Each is a tab in the project's one row; nothing is removed (table below). Approved and landed |
| C S7c, a machine's tabs on the phone (agent-62) | The one long page of a machine | Its parts are the window's four tabs; nothing is removed (table below). Approved and landed |

### S7a on the phone, before → now (agent-62, t-11055)

Read and approved by the maintainer, 2026-12-20 ("evet, S7a girsin", relayed by agent-224). Taps are counted from a screen other
than Home. Every row is the same or easier; the reachability e2e checks each one
(`phone.*` in `scripts/reachable.json`).

| # | What | Before | Now | Taps |
|---|---|---|---|---|
| P1 | Needs you, every request | A bar tab | The Home tab: Home lists every request card at its top, past three folded to "Show N more" in place. #/needs lands on Home with every card unfolded | 1 → 1 |
| P2 | The Needs you count | On the Needs you tab | On the Home tab, the bar's only count | Same |
| P3 | Board | A bar tab | The same screen (#/board), named Projects | 1 → 1 |
| P4 | Team chat | More → row | A bar tab | 2 → 1 |
| P5 | Machines | More → row | A bar tab, with the bar under the page | 2 → 1 |
| P6 | More | A bar tab | ⋯ in the header of Home, Agents, Projects, Team chat and Machines | 1 → 1 |
| P7 | More's rows | Team chat, Changes, Clipboard, Usage, Machines, Map, Settings, Start an agent, Preview, Lock | The same, without Team chat and Machines (P4, P5) | 2 → 2 |
| P8 | Settings | More → row | Still there, and also the gear in Home's header | 2 → 2 (1 on Home) |
| P9 | Start an agent | More → row | Still there, and also the + in Agents' header | 2 → 2 |
| P10 | Clipboard, Preview | More → row | Still there, and also buttons on an agent's screen | 2 → 2 (1 there) |
| P11 | Changes, Usage, Map, Lock | More → row | Unchanged | 2 → 2 |

### S7b on the phone, before → now (agent-62, t-11055)

Read and approved by the maintainer, 2026-12-20 ("evet, S7b girsin", relayed by agent-224). A project on the phone gets the window's tab row (DetailTabs over `useProjectTabs`):
Overview, Tasks, Flow, Team, Workspaces, Changes, GitHub, Project settings last, in one row that scrolls sideways with a fade at the
edge that has more. No tab is in a menu. Taps are counted from the bar's Projects. Every row is the same or easier; the reachability
e2e checks each tab by a tap and by its address (`phone.project.*` in `scripts/reachable.json`).

| # | What | Before | Now | Taps |
|---|---|---|---|---|
| R1 | Tasks | The first view under the project's name; the screen opens on it | Unchanged: opens on Tasks (the window opens on Overview) | 0 → 0 |
| R2 | Team, Flow, Workspaces | In the strip while they fit; at 320 the last ones went into the strip's More | A tab in the row (a swipe brings the far ones in sight) | 1–2 → 1 |
| R3 | GitHub, Project settings | The strip's More → row | A tab in the row, Project settings last. The menu's words (`projects-tab-more` "More", `projects-tab-more-on` "More: {name}") go with it | 2 → 1 |
| R4 | Overview | Not on the phone | The row's first tab | new (1) |
| R5 | One project's changes | More → Changes, every project's together | A tab in the project, with its count; More → Changes keeps every project's | 2 → 1 (2 still there) |
| R6 | A project's address (`#/projects/<id>[/<tab>]`, the window's links) | Opened Home on the phone | Opens that project and tab; `#/projects` is the Projects place | new |
| R7 | Back | Left the project's screen | Steps back through the tabs chosen, as in the window (each tab is an address) | Same screen reached, one step per tab |

### S7c on the phone, before → now (agent-62, t-11055)

Approved by the maintainer on 2026-12-20 ("önerilerine evet", relayed by agent-224) and landed. A machine on the phone's Machines page gets the window's tabs (DetailTabs over
`MACHINE_PARTS`, as the window's Machines place since S3): Overview, Updates, Permissions, Settings last. Each tab draws the parts the
window's tab draws (NetworkView's `part`), so the two frames never differ. Taps are counted from the bar's Machines. The reachability
e2e checks each tab by a tap and by its address (`phone.machine.*` in `scripts/reachable.json`).

| # | What | Before | Now | Taps |
|---|---|---|---|---|
| M1 | The list of machines | `#/machines` | Unchanged | 0 → 0 |
| M2 | A machine | Manage on its card | Unchanged; it opens on Overview | 1 → 1 |
| M3 | Its activity, agents, Start an agent | On the one long page, at its top | Overview, the first tab | 1 → 1 |
| M4 | Updates and maintenance (update, restart, clean up, Forget), agent updates | On the one long page, by scrolling | The Updates tab | 1 + scroll → 2 |
| M5 | Permissions (typing, take over, start grants, flows) | On the one long page, by scrolling | The Permissions tab | 1 + scroll → 2 |
| M6 | Settings (Rename, Copy the machine's ID, Agent settings, the frame colour) | On the one long page, by scrolling | The Settings tab, last | 1 + scroll → 2 |
| M7 | Its system, online or not, Hub or Standby | The card's head | A line over the tabs; the facts (version, address, last seen) are Overview's first line | Same |
| M8 | The window's machine links (`#/machines/<id>/<part>`) | Opened the machine's long page | Open that part | Same screen, 0 → 0 |

M4–M6 trade a scroll for a tap: on a phone the long page put Settings several screens down; now each part is one tap, and no part is
in a menu. Nothing is removed.

Two layout changes come with it, both on the phone's page frame only:
- A tab's part opens under its head and tabs; the page doesn't scroll past them, as it did to the card on the long page.
- A short page, such as one part of a machine or a Settings section, keeps the bottom bar at the screen's bottom instead of under its
  last line. The tab rows of that frame take a finger (44 px), as the board's do (S7b).
- A tab row on the phone starts at the start with one even gap (the window keeps Settings at the end), and a machine's frame colour
  label sits above its four swatches (agent-272's M1 and M2).

## 4. Questions for the maintainer, answered

The maintainer answered all six on 2026-12-20 (about 02:00, relayed by agent-224): "önerilerine evet", yes to every recommendation
below. So Q1 and Q5 are built (t-11691); Q2, Q3, Q4 and Q6 stay as they are.


- **Q1** (L3): Bring the Needs you place back beside Home's queue, as a list of every request as full cards? Recommended: yes, as Home's
  "Needs you" group opening a page of all its cards, so both ways work.
- **Q2** (L4): Bring the Changes place back to the icon bar? Recommended: no, now that the sidebar's Changes (L1) is 1 click beside any
  place again. Ask if one click from the icon bar matters more.
- **Q3** (L5): Bring the raw #project / #team rows back? Recommended: no; they showed the same messages as the room.
- **Q4** (L6): Show the machine figures in the phone's Usage again? Recommended: no; they are in Machines, and Usage names the plans.
- **Q5** (L7): Should Home's sidebar start open again? Recommended: yes, now that it holds six subjects again.
- **Q6** (L9): The old frame is gone, as the ADR planned. Recommended: keep it gone; everything it had is in the shell.

## 5. The lasting guard

`scripts/e2e-reachable.mjs` (t-11613, part 3) opens, at 1440 wide and as a phone, everything listed in `scripts/reachable.json`. It
fails if one is missing or shows a page error. The first list holds 56 rows:
- every place;
- a project's tabs and All projects' Changes;
- the Machines tabs and the Settings sections;
- the right sidebar's six subjects, with two of their keys;
- the palette and the top bar's More and Tools menus;
- the phone's screens.

Pane subjects join with t-11609's step and dialogs with the slices that touch them. Every UI slice runs it before its push and adds
what it adds to the list. A row leaves only with the maintainer's OK. A red control proved it: with Clipboard taken out of the sidebar,
`sidebar.clipboard` fails.
