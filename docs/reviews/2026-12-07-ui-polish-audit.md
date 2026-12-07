# UI polish round, December 2026: audit and plan (t-3703)

Date: 2026-12-07. Author: blackview/agent-199, for agent-191 and the maintainer. Status: **draft, parts 1 and 3** (findability from
the code and the newest shots; click counts and the per-surface shots are confirmed on fresh shots in a browser slot, part 2; mockups,
part 3). Docs only: nothing here changes the product. Building waits until the 0.3.58 tag.

The maintainer's aim (2026-12-07, through agent-191): even an experienced developer spends too long finding where things are, so
**findability comes first, visual polish second**. Rules this audit measures against: [visual-language.md](../ux/visual-language.md)
(ADR-0024: Glance / Focus / Deep, at most one primary action, two levels of navigation, the UI vocabulary, the widget kit) and the
maintainer's standing notes (no thick coloured bars, short sidebar text, a better Needs-you area, some colour, one widget kit, mockups
before code).

How this part was made: the window's code at `main` 8ed10300c (`Console.tsx` for the title bar, the agent list, the panes, the right
rail and the status line; `rail.ts`, `layout/panels.ts`, `keys/commands.ts`, `HeaderLinks.tsx`, `BoardView.tsx`, `phone/`), the
locale words in `locales/en/web.ftl`, and the newest shots of each surface in `docs/ux/screens/` (2026-12-02 to 2026-12-06) and
`docs/screenshots/visual-pass-2026-11/` (2026-11-26, older: used only where the code shows the same thing). A step count is the
number of clicks or keys from Home with nothing open. Every count below is read from the code; part 2 confirms each on the live
window.

## A. Findability test: 15 everyday jobs from Home

Desktop (1440 × 900) first; the phone where it differs. **Label shows** means the entry point's words are visible without a hover,
the palette or a menu. Rating: green (found at a glance, 1–2 steps), amber (findable, but behind an icon, a hover, a filter or a
different word), red (wrong word, no route, or a dead end).

| # | Job | Entry point today | Steps | Label shows | Words | Rating |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | See which agent needs me and give the OK | Home's Needs-you card (Allow on it), the card over the window, the rail's bell | 1 | yes | yes | green |
| 2 | Start an agent on a project | Agent list's `+` (icon), a project row's `+` (on hover), Tools has none; phone: **Start** in the bottom bar | 1 + the Start window (machine, folder, kind) ≈ 4 | no (desktop), yes (phone) | yes | amber |
| 3 | Switch project | The agent list's **All projects** drop-down (a filter) or its Project grouping; the palette finds a project by name; no project switcher in the title bar | 2 | partly | yes | amber |
| 4 | Open the task board | The right rail's **folder** icon, named **Projects** on hover → the projects list → a project → **Tasks** tab | 3 | no | **no**: the board is called "Projects" | **red** |
| 5 | Create a card | **Add task** on a shared project's board only; a machine's own board has no way to add a task in the window | 4 / none | yes, where it exists | yes | **red** |
| 6 | Hand a task on | Card → **Details** → Checkpoint → **Hand on at checkpoint…** → agent → confirm (only when the holder wrote a checkpoint) | ≈ 6 | yes, once on the card | yes | amber |
| 7 | Read and answer Team chat | The rail's **chat** icon (badge, name on hover) → the panel. Reading works; **the window cannot send** a Team chat message | 1 / none | no | yes | **red** (answer) |
| 8 | See plan limits per account and per project | Per account: **Usage** in **Tools** and the palette, and the rail's **gauge** icon only while there is data; a `97 %` chip on an agent's row; per project: a project row's `…` (hover) → **Plan limits…** | 1–3, places that come and go, two names | partly | "Usage" vs "Plan limits", "route" | **red** |
| 9 | See a project's changes and review them | The rail's **diff** icon (**Changes**, badge) → an agent's changed files → **Review** (the diff dialog). Changes are per agent, not per project | 2–3 | no | yes | amber |
| 10 | Open files | **Tools** → **Open Files beside** (needs an agent in focus), or **Open the File manager beside**: two panels, "Files" and "File manager" | 2 | yes (Tools) | two names | amber |
| 11 | Find machines and their state | The title bar's **stack** icon (**Machines** on hover), the status line's "N machines online", the palette; phone: **Machines** in the bottom bar | 1 | no (desktop) | yes | amber |
| 12 | Find settings and themes | The title bar's **gear** icon (hover); the theme picker is one icon, **Choose theme** (hover), that opens a dialog; the theme editor and the themes gallery are inside Settings or the palette | 1–3 | no | yes | amber |
| 13 | Find the Office | The title bar's **map** icon (**Map and 3D Office** on hover), **Tools** → **Map**; phone: **Tools** → 3D Office | 1 | no | three names: "Map and 3D Office", "Map", "3D Office" | amber |
| 14 | Stop or restart an agent | Stop: a row's or pane's `…` → **Close agent** (no word "Stop"); restart: the agent list's **Closed** section → **Start again** / **Resume** (confirm) | 2 | no (`…`) | "Close" for stop | amber |
| 15 | From a board card to its agent's terminal | The card's holder chip is not a link; **Details** offers its conversation, files and history, never the terminal | none | — | — | **red** |

**The red jobs, and why they hurt most:**

1. **The task board has no name of its own (job 4).** The rail calls it **Projects** with a folder icon, the agent list groups by
   project, and the board's dialog is titled with the project. A developer looking for "the board" or "tasks" finds no such word
   anywhere until the dialog's **Tasks** tab. Team (roles) is a tab inside the same dialog, two levels down.
2. **Plan limits are split and hidden (job 8).** "Usage" (Tools and the palette, and a rail item that comes and goes with the data)
   and "Plan limits…" (a hover-only `…` on a project row) are two places with two names for one question, and the view speaks of
   "routes".
3. **Dead ends (jobs 5, 7, 15).** A machine's own board cannot get a new card from the window; Team chat can be read but not answered;
   a board card cannot open its agent's terminal. Each is a place the person reaches and then cannot do the obvious next thing.

Every amber job has the same cause: **the window's places are icons whose names show only on hover** (the right rail's five, the title
bar's map, gear and stack), so they are found by trying, not by reading.

## B. Today's navigation map

The full map, every page, panel, tab, menu, chip, command and key checked against the code, with each place's home in the new
shell, is agent-192's [2026-12-07-ui-navigation-map.md](2026-12-07-ui-navigation-map.md); its corrections to parts A and B are
folded in here. The summary:

Every place, how it is reached, and where it repeats. ✱ = reached only through an icon's hover name, a hidden `…`, or the palette.

**Title bar** (left to right): the `A` mark; **Home** (the page title, not a link); show-the-agent-list icon (when hidden); the search
field (**Search or run a command**, the palette, Ctrl K); **Preview** (when a preview exists); **Tools** ▾ (open Terminal / Changes /
Files / File manager beside, then Needs you, Projects, Team chat, Usage, Map); the layout menu; the theme picker (one icon, **Choose
theme** ✱, opens a dialog);
**Map and 3D Office** ✱ (map icon); **Settings** ✱ (gear); **Machines** ✱ (stack icon); **Lock**.

**Left: the agent list** (**Agents**, Ctrl B): filter field, **All projects** drop-down, grouping Machine / Project / Agent / State;
a Needs-you group at its top that repeats rows found again below; per-row `…` ✱ (Copy last reply, Mute this agent's sounds, Close
agent); Rename as a pencil on hover or F2 ✱; a project row's `+` ✱
and `…` ✱ (Plan limits…, Remove); **Closed** and **Stopped** sections with Start again / Resume; **Add a project**.

**Centre: panes and tabs.** **Fleet** (Home's tab, called **Home** in the title bar and the palette), agent panes (terminal or
conversation), and tool panes (Terminal, Changes, Files, File manager, Conversation, Preview, Map, Theme); a tab group's `+` offers
Start an agent, New terminal and the same list as **Tools**.

**Right: the rail** (icons only ✱, Alt+Shift+1…5): **Needs you** (bell), **Changes** (diff), **Projects** (folder: the board),
**Team chat** (chat), **Usage** (gauge, only with data). Opening one shows the side panel.

**Status line:** "N machines online" (a link to Machines), "N agents", "N needs you" (opens the rail's Needs you).

**Pages** (leave the window): Settings `#/device/…` (with Keyboard, themes, the gallery link), Machines `#/machines`, the activity
log `#/audit` (palette only ✱), the gallery `#/catalog` (Settings or palette).

**Dialogs:** the Start window, a project's board dialog (tabs **Tasks**, **Team**, **Workspaces**, **GitHub**, **Board settings**),
a card's Details (with Checkpoint, Where it could go, history), the diff, files and history dialogs, Plan limits.

**Phone:** a bottom bar **Search**, **Start**, **Machines**, **Settings**, **Tools** (Projects, Team chat, Usage, 3D Office);
Home lists Needs you and then the machines; the Needs-you dock at the bottom.

**Duplicates:**

- A request that needs you is shown up to six times on desktop Home: the stat tile, Home's Needs-you section, the rail panel, the
  bell's badge, the status line and the agent list's Needs-you group (which repeats the row under its project). The phone shows the
  same card in its list and in the dock. A seventh use of the name: Settings has a section **Needs you** for the notification
  settings, not the requests.
- Home has three names: **Home** (title bar, palette), **Fleet** (its tab) and the stat tiles' "Machines online".
- The board, Team chat and Usage open from both **Tools** and the rail; Machines from the title bar, the status line and the palette.
- The grouping control (Machine / Project / Agent / State) is drawn twice, in the agent list and on Home (one preference, both
  follow it).

**Dead ends:** a machine's own board (no Add task); Team chat (read only); a card's holder (no way to its terminal). **A place that
moves:** the rail's Usage comes and goes with the data (Tools and the palette always offer it).

**Palette or hover only:** the activity log; the three title-bar places and the rail's five (hover names); plan limits per project
(`…`); Close agent (`…`).

**Different place on different surfaces:** the board is the rail's third item on desktop and **Tools** → Projects on the phone;
Machines is an icon on desktop and a labelled tab on the phone; Start an agent is an icon in the agent list on desktop and a labelled
tab on the phone; the Office is an icon on desktop and a **Tools** entry on the phone.

## C. One navigation model

**The maintainer's layout (2026-12-07):** far left a narrow **icon bar** of places with counts as badges (Home, Needs you, Agents,
Board, Team chat, Changes, Usage, Office, and Settings at the foot), with a short label under each icon (agent-191's call, 2026-12-07,
once the maintainer left the design calls to the team; the mockup still shows icons only beside it); beside it a **second area** whose
content depends on the place (Agents with the tabs **Machines | Projects | Agents | States**, which replace today's grouping control;
Board with its projects and filters; Team chat with its conversations; Usage with accounts and projects; Settings with its sections);
the **main area** shows what is chosen there. It replaces today's left agent list, the right icon rail and the right-side panels. The
mockup, every place at a real load in both themes with the journeys beside today's path and the three top fixes, is
[docs/ux/mockups/2026-12-shell/index.html](../ux/mockups/2026-12-shell/index.html).

The rest of the model holds within that layout:

- **One home per thing.** A request lives in **Needs you** (and as Home's top card); everywhere else it is a count or a dot. The board
  is **Board** everywhere (never "Projects"); a project's Team and Workspaces are entries in the Board's second area, named the same
  on the phone. "Usage" and "Plan limits" become one place, **Usage**, its accounts and projects listed in its second area.
- **One place for an agent's actions:** the agent's header (pane or phone screen) carries Open terminal, Conversation, Files,
  Changes, Stop, Restart and Rename as named actions, and every other surface that shows the agent (a board card's holder, a Needs-you
  card, an Office desk, a usage row) opens that header. That closes job 15's dead end and gives job 14 a plain **Stop**.
- **The phone mirrors it:** its bottom bar keeps five labelled places (Home, Needs you, Agents, Board, More), and More holds the rest
  in the same order and words as the icon bar.
- **Close the dead ends:** Add task on every board the person may change (a machine's own board too, where the machine allows it),
  a Team chat composer for the person, and the holder chip as a link.

ADR-0024: the layout keeps two levels (place → item), machines as a tab and a filter, two side areas and one primary action; it
changes Glance (an icon bar and a second area beside Home) and the attention strip's form, so the build waits for a Proposed
ADR-0024 amendment, drafted after the maintainer has seen the mockup.

## D. Visual findings per surface (first three; the rest follow with the fresh shots)

1. **Needs you is everywhere at once** (Home, the rail, the agent list, the status line, the phone's list and dock): see B,
   duplicates. Fix: one home (C), counts elsewhere; on the phone the dock only, with the list's section folded to a count.
   Built in the shell (t-3703, agent-191's call, 2026-12-07): Home shows the first request and "N more in Needs you"; the window's
   own card over everything and its corner banner are off under the shell (`AttentionLayer` `quiet`), while a request to join, the
   address card, the tab title's count and a background notification stay. The old frame keeps both until it goes.
2. **Plan limits reads as an engineering report** (`ProjectQuotaView.tsx`, shots `quota-view-*`, `project-quota-*`, 2026-12-06):
   uppercase section titles (line 31, against "section titles are sentence case"); **Little left** in red (`routeTone` → danger, while
   red means failed or destructive and the quota sign is amber with its triangle); agents shown by id (`laptop/agent-1`) instead of
   their name and avatar; "route" throughout; the settings ask for route names typed and separated by spaces. Fix: kit section titles,
   one row per plan with a meter-like state in the quota family, agents as avatar rows, a chip picker for the plans a project may use,
   and a UI word for "route" (proposal: "plan", added to [glossary.md](../glossary.md) once agreed).
3. **The checkpoint is a wall of prose** (`TaskCheckpoint.tsx`, shots `task-checkpoint-*`, 2026-12-06): "Written by amber today,
   9:32 PM. In its own words:", full 12-character hashes as large chips, a two-line "not checked yet", and a disabled button with a
   sentence under it. Fix: a header line (avatar, name, time), the words as the quote, short hashes, one status line with an icon,
   and the hand-on button left out (with a short reason in the header) where it cannot be used.

## E. Next

- Part 2: fresh shots on `main` (`scripts/screenshots-visual-pass.mjs --audit --out docs/screenshots/polish-2026-12`, plus the
  quota, checkpoint, team, sidebar, pane-header and Needs-you scripts) in both themes at 1440 × 900 and 390 × 844, in a blackview
  browser slot; the step counts in A checked on the live window; the per-surface findings with the cross-cutting section
  (type scale, spacing, the one kit, colour).
- Part 3: the window-shell mockup (C) and before/after mockups of the top fixes, in both themes, from `tokens.css`: drafted in
  [docs/ux/mockups/2026-12-shell/index.html](../ux/mockups/2026-12-shell/index.html), the maintainer reviews it next.
- Settings, the header and the status bar: [inventory and regroup](2026-12-07-settings-regroup.md) (every setting today, short
  sections, what goes because a default works; proposals until agent-191 or the maintainer says yes).
- Then build slices, one surface each and under an hour, after the 0.3.58 tag.
