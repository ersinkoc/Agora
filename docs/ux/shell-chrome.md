# Window chrome: bars, sidebars and the one menu (t-3977)

Status: **design for review** (step 1 of t-3977; agent-191 approves the shots before anything is built). Mockup:
[mockups/2026-12-chrome](mockups/2026-12-chrome/index.html), on the token values of the shell kit
([mockups/2026-12-shell](mockups/2026-12-shell/index.html)). It folds in t-3974: the old title bar's right side in the top bar (part 2,
already drafted) and the right sidebar (part 1). The rules are [visual-language.md](visual-language.md) (ADR-0024 and its Amendment A):
design tokens only, the UI vocabulary, no thick coloured left bars, short sidebar text, some colour, the 4/8 px steps.

The maintainer (2026-12-07), on the 0.3.59 shell: "daha da iyi olmalı tüm menüler sidebars, top ve bottom barlar her şey". Every
menu, both sidebars, the top bar and the status bar should be better, as one kit.

## Gaps in today's shell, ranked

Measured on agent-192's 0.3.59 smoke shots (both themes, 1440 × 900 and 390 × 844) and on the menu code.

| # | Gap | Where | Fix (section) |
| --- | --- | --- | --- |
| 1 | The top bar's right side is empty: Preview, Tools, Layout, the theme, the map, Settings and Machines of the old title bar are gone. | top bar | [Top bar](#top-bar) (t-3974 part 2; t-4268 leaves the map, Settings and Machines to the icon bar and puts Preview and Layout in More) |
| 2 | There is no right sidebar: Needs you, Projects, Changes, Team chat and Usage beside the work are gone. | frame | [Right sidebar](#right-sidebar) (t-3974 part 1) |
| 3 | Agents' second area: "Group by" is a segmented control that cuts "Machin…" and marks the choice with a bright outline unlike Home's; rows and groups are boxed cards with double borders; "All projects" is the browser's native select; filter and select take two rows. | second area | [Second area](#second-area) |
| 4 | The status bar says only "2 machines online": nothing about who works, who waits, what is unread, or the plan. | status bar | [Status bar](#status-bar) |
| 5 | Menus have no icons, no shortcuts, no reason on a disabled row (only a 40 % fade), no submenu chevron, no danger colour, and no typing a letter to jump. | every menu | [The one menu](#the-one-menu) |
| 6 | Pane tabs cut their names ("claude-c…", "f.. · mint 1") and leave a gap where the kind was; the tab strip and the pane header are two toolbars; the header's small icons (history, file, split, full size) have no names. | panes | [Pane strip](#pane-strip) |
| 7 | Icon bar counts differ in shape and colour from place to place, and no tooltip names the place when the labels are off. | icon bar | [Icon bar](#icon-bar) |
| 8 | On a phone a menu is a small popover over the content (the Tools menu covers the list), with 28 px rows. | phone | [Phone](#phone) |

## One button kit for every bar

Two buttons, used by the top bar, the sidebars, the status bar and the pane headers alike:

- **Icon button** 28 × 28 px (16 px icon, `radius-s`), and **text button** 28 px high (icon, label, a 14 px chevron when it opens a menu).
- **States**, the same everywhere: rest (muted text, no fill); hover (`surface-2`, text colour); keyboard focus (a 2 px accent ring, 1 px
  off); pressed (text mixed 12 % into the surface); open or current (`tint-accent` fill, accent colour, `aria-expanded` or
  `aria-current`).
- A count sits on the icon's top corner as a 15 px pill: neutral (`surface-2`) for counts, `state-needs-you` for what waits on the person.
- Every icon button has its name as a tooltip and an `aria-label`; the tooltip shows the shortcut from the key registry when the
  command has one (the sidebar switch and Lock included).
- Motion: menus, sheets and tooltips fade and drop 2 px in 120 ms, and not at all under `prefers-reduced-motion`.

## Top bar

Left to right, on a three-column grid so the search is centred on the window (as built in t-3974 part 2):

1. The mark (Home) and where you are (place › choice › item, unchanged from t-3845).
2. The search and command field, centred, 12–28 rem wide, with its `Ctrl K` key.
3. The connection, only while the link is not live: `Connecting…` or `Offline`. Retry is not here: it is offered once, in the offline
   banner (Home's, the Agents list's card), so the window never offers it twice (t-5390, UI round 9 finding 2).
   While it is live, `Catching up` when the window is a few seconds behind what the hub sends it (t-5406); never beside
   `Connecting…`.
4. (Until ADR-0024 Amendment D move 3, the maintainer's "evet" of 2026-12-20, slice N2c: **Tools ▾** as a text button and **Choose
   theme** as an icon button sat here, t-3974 part 2. They are More's rows now, at every width.)
5. **More ⋯**, always there: **Preview** (while a preview exists; it opens the Preview pane in Agents), **Layout** (a submenu),
   **Tools** (a submenu: the four tools beside the focused agent, then Overview, Needs you, Projects, Team chat, Usage, Map and Theme as
   panes, each beside its own place: t-11609, the maintainer's reversal of ADR-0024 Amendment C's C4) and **Choose theme**, with the
   same commands and keys as before. Preview
   shows its key when the person gave `panel.preview` one. While a preview suggestion has arrived that the Preview pane has not shown
   (ADR-0088 Amendment B), More carries a small accent dot, its name says so, and its Preview row says **New suggestion**; the phone's
   More list says it on its Preview row (t-10930). The agent's own pane offers **Preview** in its header and at the top of ⋯. A narrow header shows a monitor with a dot in place of the port. The button's name still includes the port
   (t-10944, preview.md). An agent that the window does not show and that asked to open an address (ADR-0196, not its machine's own
   loopback, which is a Preview card) lights the same dot until More is opened, and More lists it under Preview: the agent's name with
   its host as the muted hint (cut short first), the whole sentence "<agent> wants to open <host>" as the row's tooltip and name. It
   lists the newest three agents, and a row after them counts the rest ("1 more agent wants to open an address") and opens Agents. An
   agent's row brings the agent, whose line has **Open**; More opens no address. With both kinds new, the name says "More, 2 new". The
   phone's More does not list offers yet (follow-ups.md).
6. The **right sidebar** switch (current while it is open) and **Lock**, quiet icons with their words as the name and the tooltip
   (Amendment D decision 4: "three quiet end icons", with More).

The map (Office), Settings and Machines are places in the icon bar, so the top bar does not repeat them (t-4268, from the t-4232 gap
audit). While the link is down More's rows stay as they are through each retry (once lost, the link stays offline until it is live), so its rows and focus do not
move with the retries (the 0.3.60 freeze). When the right side does not fit (the Windows app at 150 % zoom and 1280 px, offline:
white/agent-85's WebView2 check of t-4268), the connection becomes a dot, its word kept as the tooltip and the name a screen reader
says, and the bar's gaps narrow. The fold is
measured, not a window width, since what the bar holds changes: the connection chip, the Windows app's window buttons
(white/agent-85's 0.3.60 freeze finding: at 1571 px they lay on each other). It opens again only with 24 px to spare, so it does not
flicker. Nothing wraps or overlaps at any width; the crumbs shorten first (`apps/web/src/shell/topFit.ts`).

Shots (t-4268, demo window, before Nightfall's N2c moved Tools and the theme into More): [More open at 1440, dark](screens/top-bar-more-1440-dark.png), [light](screens/top-bar-more-1440-light.png);
[the bar at 1280, dark](screens/top-bar-1280-dark.png), [light](screens/top-bar-1280-light.png).

## Icon bar

As built (t-3703): the places as icons, each with its name as its tooltip (hover and focus) and its accessible name. Icons only is the
default from ADR-0024 Amendment D's move 1 (the maintainer's "evet", 2026-12-20; slice N2b): a short name under each icon is the choice
"Show names under the place icons" in Settings → Appearance (`agora.shell.bar`; until then no control set it, so every window moves to
icons only). One
count pill everywhere (neutral, or the needs-you colour for Needs you). The current place is the brand's tile: the gradient with
white on it (Amendment D decision 2); a window drawn flat keeps the accent tint.

Above Settings, the **Health** ring sums up every machine's figures and shows Machine health in the second area without changing the
main area ([main-window.md](main-window.md), #1280).

Above Health, the **ring of agents** says at a glance how many work and how many stand idle (t-17929; `shell/FleetRing.tsx`). Its parts are
the agents that work (a full band), stand idle (a thin line) and wait for the person (a thick amber band), so they differ by more than
colour. Under it are two numbers, working and idle, with their words where the bar has names; over 99 it says "99+". Its accessible
name says every count, those on an away machine too. Idle is an agent that finished its turn, looked at or not; a plain shell is not
counted (`fleetPart`, net/fleet.ts). One that is busy in the background stays counted as idle, and the name says so: "4 idle, 1 of them
busy in the background". It is grey while the link is down, and not there while no agent runs.

- A press lists the agents in the second area, as Health does: idle ones first, the longest idle at the top, each with its machine,
  project, time and last task. It stays while its agents are opened one after the other. With a project open the list can be only that project's.
- "Open" of the notice that several agents are idle shows the same list.
- A phone has one line with the counts under Home's requests.
- Tests: `shell/fleetRing.test.tsx`, `net/homeQueue.test.ts`; pictures: `scripts/screenshots-agent-ring.mjs`.

The frame (this bar, the top bar, the list beside the bar and the status bar) stands on the window's deep `ground`, without lines. The
work sits on one canvas (`surface-0`) with large corners (`radius-l`), 12 px off the list and off the window's end, with a soft glow of
the brand's two hues at its top; its cards are a step up (`surface-1`), and the right sidebar's open panel is a `side` panel on it
(ADR-0024 Amendment D, slice N2a). The 24 px of gaps are counted where the window measures what fits (`canvasInset`, nav.ts). The top
bar's search is a round pill. A window drawn flat (`layout: flat`: Classic and High contrast) keeps the framed look: the frame the
window's darkest surface and the panes it holds a step lighter ([visual-language.md](visual-language.md)).

Going to another place, the current place's tint slides from the place left to the new one on the spring (the selection slide of
ADR-0024 Amendment B; `useSelectionSlide`); the right sidebar's chosen tab does the same, and nothing moves under reduced motion or with
the Motion setting off.

## Second area

For Agents (the others follow the same parts):

- The head row: **Start**, and the fold button at its end. The head has no title beside the labelled icon bar (the place's name is under
  its icon and in the crumb); with icons only, the title names the place (t-4268, notes-199.md).
  Shots: [Needs you, dark](screens/side-no-title-needs-1440-dark.png), [light](screens/side-no-title-needs-1440-light.png);
  [Settings at 1280, dark](screens/side-no-title-settings-1280-dark.png), [light](screens/side-no-title-settings-1280-light.png);
  [icons only](screens/side-icons-title-1440-dark.png).
- One row: the filter field and a **project** text button (`All projects ▾`) that opens the shell's own menu: All projects (checked by
  default), then each project with a check and its agent count at the right, then **Open a project…**. It replaces the native select.
- Group by as four short tabs, **Machine · Project · Agent · State**, with a 2 px accent underline on the chosen one; no word is ever cut.
- Rows of 40 px with no frame (`radius-s`), each on its own tile of `surface-1` inside its group, 4 px apart, so a group's agents and
  shells can be counted at a glance; the current one filled with a strong accent tint, well past hover, and its group's band and frame
  tinted in the accent too. An agent's avatar there is a round chip in its colour, with no ring. Group headers with a count, no double
  borders.

An empty place's second area (an empty Board or Changes) is never a blank column: it shows the place's calm line and one hint (what
will appear there, or the next step), in the muted colour, at the top of the area; it does not collapse, so the main area does not jump
when something arrives (agent-191, from mac/agent-67's check; agent-85, t-4126). Team chat lists its rooms by name instead (t-5392).
Home's list is the queue (ADR-0024 Amendment C, S5c, t-11053; `shell/HomeQueue.tsx`, `net/homeQueue.ts`): **Needs you** (requests and
machines asking to join, the one that runs out first on top, then the agents that wait in their terminals), **Review** (reports
waiting for the person's decision on a board they may decide), **Unread messages** (rooms and conversations with messages their agents
have not read, the latest five, each "N unread", under Team chat's count; a row opens Team chat there, and **Open Team chat** follows
when there are more), each drawn only while it holds something, and **Overview**
last. Choosing a request shows it whole in the main area with Allow and Deny; a machine asking to join, its card; a report,
its task with the Board's own Read report, Accept and Return to Backlog; the Overview, the agents by state (Needs you, Working, Finished or failed,
Stopped or idle: an agent that waits is not counted as working; one whose
machine is away stands last in Working and is counted beside it, "Working 2 · 1 away", `workingCounts` in `net/fleet.ts`). While Home's list is open beside it, the Overview starts at Working: the
list's first rows are what needs you, and the head's "N need you" is a link to the first of them; with the list folded, its Needs you
group is back (the maintainer's (b), 2026-12-20). Under a request or a report, **Working** (at most five) follows in the card's
column as Working cards (below); the list's own Overview row is the way to the rest. A **Working card** (ADR-0024 Amendment D,
decision 7.4, move 4; `context.working` in `AgentTile.tsx`) is the agent's kind mark on its tinted tile in its state's ring (from
32 px the ring stays, decision 6), its name over "machine · project", its last line on one mono line in the inset, the signs that warn
(a team role, acting without asking, a plan near its limit), then its model · effort and, quiet at the end, its state's word with how
long it has been so ("Working · 12 min"; no pill); what the window does not know is left out,
and there is no progress line yet (a plan's step count does not reach Home: follow-ups). The Overview's Working group draws the same
cards; its other groups keep the short cards (decision 9). With nothing chosen and something waiting, Home is one page (t-16411, the
new look's slice 6): its head counts the agents that wait ("3 agents need you"; with none, it names the machine asking to join), a flow
near or at its end and a machine asking to join are named beside it with Working now's count, which jumps down to it; then every request,
machine asking to join and waiting agent as a card, the one that runs out first first, under one answer guard (T44), each answered as on
the All page (Allow only beside a request read whole there, else **Review**, which opens `#/home/needs/<id>`); then Working now beside
Review and the unread messages. A request answered or gone from its own page goes back to this page. With nothing waiting Home is the
Overview, written as plain `#/home`, and the reports in Review stay one press away in the list; the Overview the person chose
(`#/home/overview`) stays while requests arrive. No row answers anything. The Needs you place is gone; its count is on Home's icon, and
`#/needs`, `#/approvals/<id>` and `#/home/needs/<id>` land on Home (`#/home/review/<task>` and `#/home/overview` are its other items;
on a phone the first is a page of its own, which Home's "One review waits for you" opens, t-19180).
The head of the Needs you group ends with **All** (the maintainer's Q1, 2026-12-20, t-11691): it opens `#/home/needs`, every request,
machine asking to join and waiting agent at once as full cards (the side panel's Needs you list, one answer guard for all, T44); a
card's Review opens that request alone. The page stays when the last one is answered, and then says all is calm.

Home's request rows end with how long each request has waited and how long it has left, short (**4 min · 2 min left**): the wait from when
the agent asked (`requestedAtMs`; left out when unknown), the rest until it expires (left out when it does not). In its last minute the
rest is counted in seconds and drawn in the needs-you colour. The request card shows the same line under its title (t-4156), its wait worded as Home's request page says it (**asked 4 min ago · 2 min
left**, t-4479), as does the phone's.

While the window waits for the hub's first word and knows no machine or agent yet, Agents shows the list's and the pane's shape in
grey (the kit's skeleton, still under reduced motion), and only after 300 ms, so a fast load never flashes it. It never says "no
machines" before it knows; a screen reader hears "Loading your fleet…" once (t-4149, `shell/LoadingShape.tsx`).

A list in the second area filters with the kit's one filter field, under the list's head and in the same place everywhere (Agents,
Usage, Settings); a page's own filter (Board, Changes, Files, Team chat) is the same field.

## Right sidebar

Beside the main area, never over it (t-3974 part 1). It holds six subjects: **Needs you, Changes, Projects, Team chat, Clipboard and
Usage**. Changes, Projects, Team chat and Usage are places too, and stay here beside every place as well (ADR-0024 Amendment C,
2026-12-19, t-11613: the maintainer wants them back after S5b had left only Needs you and Clipboard).

- 320 px wide at first (dragged on its inner edge, 260 to 560 px), a 40 px header with the tab's name and a close button, then
  the icon tabs (Needs you and Changes with their counts as pills, Team chat with its unread count; `Alt Shift 1…6` in this order;
  Usage only once there is something to measure or a machine is known), then the tab's list. A key keeps its subject: when Home
  leaves its Needs you tab out, `Alt Shift 2` is still Changes and `Alt Shift 1` opens nothing.
- Closed, it keeps a 44 px rail of the same icons with their counts; a click opens it on that tab. The tab is remembered per window;
  open or closed per place, once the person opens or folds it there (t-4267). A place with no choice keeps the default, open, except
  Settings and Team chat. Home starts open again (the maintainer's Q5, 2026-12-20, t-11691; t-11053 had folded it), without its Needs
  you tab; once the person folds it there, it never opens by itself when a request arrives.
- The top bar's sidebar switch opens and closes it. Needs you shows compact request cards with Deny and Allow; the full card is Home's.
  It never repeats what the window shows (t-4267): on Home, whose list is the queue, it has no Needs you tab: it opens on the next
  subject, and the subject this browser chose stays saved (t-5470). A saved subject the sidebar does not offer now (Usage with nothing
  to measure) opens Needs you.
- **On Home it is a quiet column** (ADR-0024 Amendment D, move 2; the maintainer's "evet", 2026-12-20). Open, it shows Home's
  **Changes** and its agents that **Finished or failed**, each under a quiet head with its count, with no header, tab strip or close
  button; a row opens its agent (a change opens its review, as the Changes tab's row does). The other subjects stay one click away:
  the top bar's panel icon walks Home's steps, one click each, folded → the column → its subjects (today's header and tabs, without
  Needs you) → folded, and says "Show details" until the subjects show. A subject's rail button or key (`Alt Shift 2…6`) opens that
  subject. Home opens on the column again each visit. While the column is drawn, Home's Overview leaves "Finished or failed" out;
  whenever it is not (folded, folded for room, the subjects open), the group is back in the Overview.
- At 1024 CSS pixels and above the panel stays inside its own column even with a larger browser font. The Start label in the
  agent list can wrap beside its fold button.
- Below 1280 px it is closed by default (at 1200 px six panes beside it were too narrow for a chat); at the phone width there is
  none (the phone has its tabs).

## Status bar

24 px, `text-12`, each part a button with the bar's hover state, the focus ring and an `aria-label` that says the fact in words
("3 agents need you"), and a way in:

- Words and dots only (ADR-0024 Amendment D decision 4, slice N2c): each fact is its words led by its state's dot, never an icon. In a
  canvas window the words are the bar's quiet colour and the dot, with a soft halo, carries the state's colour; a flat window (Classic,
  High contrast) keeps today's tones for the words.
- left: **3 of 4 machines** (Machines, the online dot), **4 working** (Agents, State tab, the working dot; agents that worked when their machine went away are said beside it, "4 working · 1 away", F518767; idle agents whose programs still compute are said
  between the two, "4 working · 1 in the background · 1 away", t-19505), **3 need you** (Home, the
  needs-you dot), **8 unread** (Team chat, words alone), and an install this window started, an update the person asked for, or a
  hand-on this window sent while it lasts (the working dot; built in t-3845 2b; the hand-on in t-4140);
- right: the plan warning when a plan is near its limit (Usage, the needs-you ring), then the window's own notes (public reach,
  plugins, safe mode). The version is not shown: the window does not know the hub's version (built in t-3977 without it).
- With the link down: **Offline · last seen 12:04** (when the window last heard from the hub, the same through each retry) with a
  hollow dot, and nothing counted as online; a window that has not reached the hub yet says **Connecting…** (t-5390).

## The one menu

`layout/Menu.tsx` already draws every menu (19 files; context menus through `contextMenu()`), with arrows, Home, End, Esc, submenus that
replace the list, right-to-left, and tiles. The upgrade adds optional fields only, so its callers stay as they are until they opt in:

```ts
interface MenuItem {
  // … today's fields (label, run, items, checked, disabled, divider, lead, hint, tile) unchanged
  icon?: IconName;        // a 16 px icon in the first column (the column stays when a row has none, so labels line up)
  command?: string;       // a key-registry id: the shortcut shown at the right is the person's own binding (keys/commands.ts)
  why?: string;           // on a disabled row: one short line under the label saying why
  danger?: boolean;       // Delete, Reset, Close agent: the danger colour, last in its group (closing a pane or a tab is not: the agent keeps running)
  heading?: string;       // a muted heading above this row, naming a group
}
```

- A row is 28 px: icon column, label, then at the right a count or `hint`, the shortcut, or the submenu chevron.
- A row's label, `hint` and `why`, and a heading, are each set in a `<bdi>` (t-11872): an agent's or a machine's name written right to
  left takes its own direction and cannot reorder the words around it. A label that is a sentence isolates its names itself.
- A dialog opened from a menu returns focus to the button that opened the menu. If the button disappeared, the kit tries the
  surrounding pane or region. A dialog with its own close action keeps it, and a new focus elsewhere takes precedence over the default.
  On touch screens the default skips text fields to avoid reopening the keyboard. Repeats of Enter, Space or Escape pressed in
  a dialog stay inside it until release, even if the terminal regains focus.
- Tab and Shift+Tab close the menu and continue from its button in the page’s normal focus order.
- Inside a dialog (a project's board, for one) a menu works as it does elsewhere (t-6385): it takes the pointer and the focus, a choice in
  it leaves the dialog open, a press outside it closes only the menu, and Escape closes only the menu (in a submenu, back one level).
  Focus goes back to what had it, inside what opened the menu (a card's button). It is a layer of its own above the dialog
  (`DismissableLayer`, `DismissableLayerBranch` and `FocusScope`, the dialog's own Radix parts).
- Hover `surface-2`; keyboard focus `tint-accent` with the icon in the accent colour; pressed a stronger accent tint; checked rows show
  a check in the icon column.
- Keys: as today, plus typing a letter moves to the next row starting with it. A disabled row is skipped by the arrows; its reason is
  visible text, so a screen reader reads it.
- The same menu serves Tools, Layout, More, the project picker, the pane and tab menus, and the agent and card context menus.
  The pane menu includes the settings for a live terminal.

## Pane strip

A pane has one strip, 36 px, that holds its tabs and its tools (it replaces today's tab strip plus header):

- **A tab**: the agent's logo in its state's ring (24 px), the name, and a close button (shown on the chosen tab and on hover, `Ctrl W`). It is
  at least 120 px wide, as wide as what it holds, and never shrinks for the others: its name is whole, or the tab is out of view behind
  **+N ▾** (t-4664); a name longer than 160 px cuts only its end. Nothing in a tab crosses its frame, whatever marks it carries (t-5159):
  the close button keeps its room while hidden, and the chosen tab of a pane too narrow for it gives way in steps: its agent number
  and its finished check (both go before the name is cut), its name (to an ellipsis, then to the avatar alone with the name as
  tooltip), its bolt and its own spacing, while the avatar, which carries the state as its ring, and the close button stay (`scripts/e2e-tab-frame.mjs`). The chosen tab sits on `surface-0` with a 1 px border, a hovered
  one on `surface-2`.
- When the tabs don't fit, a **+N ▾** text button lists the hidden ones (the one menu).
- **Tools**, at the right: **⋯** with the rest (the views, Restart and Stop are the head card's, below): History; Split right, Split down, Maximize, Take out of the tabs; Copy agent name, Mute this agent's
  sounds; Reopen closed tab (`Ctrl Shift T`), Close pane (`Ctrl W`; not in the danger colour, since its agent keeps running). Every
  icon button has its name as a tooltip.
- **The head card** (t-16001). A pane shows the agent, project, machine and known branch across Terminal, Conversation, Files, Changes and Tasks.
  The branch comes from the agent's own workspace. On a wide pane the details share one row. A narrow pane and the phone
  reserve a second line even before a branch arrives, so a change cannot move the terminal or a pending request.
  The branch shortens first, keeping its end, then the project and finally the machine. The full text stays available on hover and to screen readers. Pressing the name
  switches between the agent and its project. The avatar ring gives the state and a wide pane also spells it out. A terminal agent
  can have both Terminal and Conversation (ADR-0168). Changes counts changed files and Tasks counts open cards, highlighting a decision
  waiting for the person. At narrow widths icons replace words and dots replace counts. Tooltips and accessible names keep both.
  **Restart** (circular arrow) and **Stop** (square) open the same confirmations as **Restart…** and **Close agent** in ⋯.
  A narrow single pane keeps those commands in ⋯. The menu is on the tab strip when the pane has tabs.
  A conversation offers search and history in the header or through ⋯. The context ring opens usage. **About this agent** in ⋯
  gives the machine, project, folder, branch, model, account, sharing, parent and address when known. **System prompt** opens directly from ⋯.
  When the agent runs without asking, asks less, is confined, has unread messages, cannot receive mail, wakes on mail or holds
  changes too long, the labels wrap below the header. With no warnings the conversation or terminal gets the space back.
  In the window's main area (the Agents place; ADR-0024 Amendment B, S5) the head is not framed: it is the pane's own top, on the
  pane's surface, with the agent's name a step larger (16 px); the warnings wrap on the same surface; the
  chosen view is a raised thumb that slides to the view picked; a project-first head's tint is the pane's top band. The tab in front
  stands on a ground of its own (`--tab-front`; Classic, High contrast and more contrast keep the accent line on its top),
  has rounded top corners, and the lines between tabs go (the filled and pill tab styles keep theirs). A pane shorter than 30rem keeps
  the lines between head, info row and screen, and more contrast brings every frame back (`shell.css`).
- **The head card's other view: the project first.** With many agents on many projects open, a tired eye can miss the small project name
  and send a command to the wrong one. A click on the card's name (or Enter on the agent's mark) turns the card of every pane on this device to its
  project's name beside the project's coloured folder (ADR-0113), with the agent's name in the project’s former place.
  The two headings use the same size and weight. A second click turns them back. The agent first is the default, and the choice
  is kept in the browser (`agora.paneHead.v1`). In project view with a branch, a generated name shows its colour word
  without the tool prefix so the branch has more room. The full name remains in the tooltip and accessible text.
  Names given by the person keep their prefix.
  A drag of the name still moves the pane and
  turns nothing, its context menu is the same, and a click leaves the focus on the pane
  (screens `docs/ux/screens/pane-head-card/project-first-{dark,light}.png`).
- **The head card takes its project's colour.** Only in the project-first view, the whole card is a soft tint of the project's colour with a hairline of it
  (the strength of every other soft tint, `--tint`), so the project is known before its name is read, also in a narrow card that has no
  room for the name. The words, the buttons, the machine's line and the focus line keep their colours, and the card keeps its size. The
  warning row under it stays plain. The background stays plain if text would fall below 4.5:1 or an indicator below 3:1.
  A project without a colour (one project alone, or a folder outside any) keeps the plain card (ADR-0113's
  amendment; screens `docs/ux/screens/pane-head-card/project-tint-{dark,light}.png`).
- **A lone agent pane has no strip** (t-4420 slice B): a frame that holds one pane showing an agent, without tabs, draws no strip; its
  head card is its strip. The avatar and name are where the pane is dragged from and its context menu opens (the name is the grip's
  tooltip), ⋯ (and Restore while maximized) and Close pane sit at the card's end, the machine's colour runs along its lower edge,
  and the focus or needs-you rule is on its top. Nothing else marks a narrow card's state, so below 28rem it keeps the state's mark
  (its word in the tooltip) in place of the pill and leaves Restart and Stop to ⋯; below 22rem the avatar alone is the grip, the name
  its tooltip (the views, Conversation and Tasks included, would leave a name under 48 px there), and below 18.5rem the card closes up (no spacer, the grip's gap halved) so the avatar with its mark, the whole views and ⋯ with Close
  still fit a card of 13rem (under 16.5rem the state's mark goes and the views and tools close up to make room for the Conversation view, ADR-0186, and the Tasks view; under 14rem the views stand edge to edge). A frame of tabs, and a pane that does not show an agent, keep
  the strip.
- **Restart…** is also in the ⋯, just above Close agent (agent-191, t-4126; agent-85). It asks first, in Close agent's confirm: "Restart
  <name>?". The confirm says the agent stops, then the Start window opens with its machine, folder, kind, account, launch settings and
  conversation chosen. A new agent starts only when the person presses Start there, and cancelling leaves it stopped. A turn under way
  gets Close agent's warning.
  - The window reads which conversation the agent holds before it sends the stop.
  - It opens the Start window once it sees the agent closed. This includes a stop that first needed a permission.
  - If the agent is not closed after 15 s, the confirm says "It hasn't stopped yet" and offers Keep waiting or Close.
  - A refused stop shows its reason in the confirm and opens nothing.
  - Launch options are never chosen for the person: they pick and confirm them again.
  - A Shell with an agent inside it starts again as the Shell.
  - Nothing here is a new command: the stop is `AgentStop`, and the start is the person's own signed `AgentLaunch`.
  - `scripts/e2e-restart-agent.mjs` covers an agent in the project folder and one in an isolated working copy.
- **The views switch what this pane shows**: the head's view buttons are one segmented control (`aria-pressed` on the one shown). Seeing a
  view beside the pane is Split right or Split down, which open the same agent in a new pane.
- **What today's agent row holds goes here** (it is the second toolbar the strip replaces):
  - the warning labels have their own space, with the branch and descriptive labels in **About this agent**;
  - the state badge becomes the tab's state dot, with the state's word in the tab's tooltip, and the head card's pill; each fact is said
    once: no row for the agent's address (**Copy agent address** is in ⋯) and no second state row (t-4239, agent-85);
  - a tab never cuts the agent's name to a stub: its colour word stays whole and the name never shows less than 3rem (48 px; the whole
    name when it is shorter, t-4097's follow-up), and the number beside it gives way first, its machine
    shrinking before "#N" (t-4239);
  - the typing grant is never hidden in ⋯, but it is not in the strip either (t-4403, the maintainer): a grant for the pane's agent is a
    slim line at the pane's bottom, under the terminal, and one for a whole project or machine shows once in the status bar;
  - A−/A+ and the terminal settings go into ⋯ under a "Terminal" heading, shown in the Terminal view only;
  - Close agent… is the last row of ⋯, in the danger colour, and Stop in the head card.
- The ⋯ rows use the key registry's commands where they exist, so their keys show: `layout.move-out` (Take out of the tabs),
  `agent.mute-sounds`, `layout.reopen` (`Ctrl Shift T`), `layout.split-right`, `layout.split-down`, `layout.maximize`,
  `layout.close-pane`. Copy agent name is the only new action.

## Phone

Under 700 px every menu is the same rows as a bottom sheet: a grab handle, the title, 44 px rows with 20 px icons, a dimmed screen
behind, closed by a drag down, a tap outside or Back. No shortcuts are shown.

## Build split

Each piece: a red-first vitest, the Docker visual baselines updated on purpose, e2e in both frames, screens in both themes,
[main-window.md](main-window.md) updated; white/agent-85 checks WebView2.

| Piece | Owner |
| --- | --- |
| Top bar (t-3974 part 2, then this spec's buttons), status bar, the one menu (`Menu.tsx` fields, typeahead, sheet) | agent-199 |
| Right sidebar (t-3974 part 1), icon bar | agent-192 |
| Second area and lists (project picker on the menu, tabs, flat rows), then the pane strip | agent-188 |
| Joins after t-3205 S11 | agent-193 |

Order: the menu fields first (the others use them), then the top bar and the status bar; the sidebars and the second area in parallel.
