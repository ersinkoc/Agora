# Main window

![Window, dark](screens/window-ide-dark.png)
![Window, light](screens/window-ide-light.png)
![Terminals side by side](screens/window-ide-grid.png)
![Full size](screens/window-full-dark.png)
![Start an agent](screens/start-redesign-agent-dark.png)

## The window shell (t-3703, ADR-0024 Amendment A)

The shell is the window's only desktop layout. It opens on Home the first time and keeps the panes in Agents.
An older saved overview pane stays in the layout data. Home shows that overview now. Below 700 px the phone layout takes over.
[Settings](settings.md) keeps the catalogs and activity log in their own sections.

**Addresses** (ADR-0024 Amendment C, S2, S3, S4, S5c and S6) follow the chosen place and item.
The window writes `#/home`, `#/home/needs` (every request as a card, t-11691), `#/home/needs/<request or join>`, `#/home/review/<task>`, `#/home/overview`, `#/agents[/<agent>]`,
`#/projects[/<project>[/<tab>]]`, `#/chat[/<room or filter>]`, `#/machines[/<machine>[/<tab>]]` and `#/settings[/<section>[/<row>]]`.
A project opens on Overview at `#/projects/<project>`. Its other tabs add a part such as `/tasks` or `/changes`.
All projects has the address `#/projects/*`. The old `#/changes` link opens `#/projects/*/changes`.
All machines' Plans and Map tabs are `#/machines/plans` and `#/machines/map`, and a machine's id is one encoded part.
On a phone the same address opens the Machines page on that machine, and `#/machines/map` opens the Map screen on its flat map.
Usage and Office keep `#/usage` and `#/office` until their icons go.
A person's move adds a step to Back. An automatic first choice (the first project or the first unread room)
replaces the address instead, as does the first place shown on load. Back, Forward, a reload
and a copied link open the place, item and tab named by the address. Older links such as `#/board`, `#/messages`,
`#/needs`, `#/approvals/<request>` and `#/device` still work and take their new form. The phone keeps its own addresses. Widening a phone
into the window opens the corresponding place (`net/placeAddress.ts`, `shell/nav.ts`).

- **Icon bar** (left, icons only, 52 px, by default; 76 px with the names under them, Settings → Appearance): Home, Agents, Projects (Changes is its tab since S4), Team chat,
  Usage, Machines, Office, and Settings at the foot. Each has its count as a badge (Home has Needs you's, in the needs-you colour, with one pulse
  for a new request; Usage a "!" for a plan at 80 % or more; Team chat and the status bar's unread count a post that reached several agents
  once, ADR-0147 Amendment B, while an agent on an older machine adds its whole count). Clicking the current place again, or Ctrl B,
  folds its second area. A window under 640 px high gets the icons-only form, so the bar rarely scrolls; if it does, it never scrolls
  sideways. Above Settings, **Health** is a ring of every online machine's health (ADR-0136 figures): its fill is the highest memory or
  CPU use, green while all is well, the text's own colour when memory is at 80 % or more or CPU stays at 90 % or more for two readings
  in a row, amber only when a disk runs low (ADR-0102), red when a disk is almost full or memory is at 92 % or more; its name and
  tooltip say the worst in words with how many more (colour is never the only sign). If some online machines have no figures and the
  others are fine, the ring keeps its measured fill in grey and says some figures are missing. An offline machine never raises it. While
  the window is not connected the ring is empty and grey, and its words and the area say the figures are the last known. A click shows
  Machine health in the second area and leaves the main area as it is. Each group folds independently and shows its count. **Needs a
  look** lists machines worst first, with their reasons above the CPU, memory and fullest disk readings. **Fine** lists only machines
  with readings. **No figures yet** lists online machines without readings. **Offline** starts folded and shows when each machine was
  last seen, if known. A tile opens its machine in Machines, and **Open Machines** is pinned at the area's foot as Agents' **Add a
  project** is. A second click on the ring, a place's icon (the current one's too, without folding) or folding the area gives the area
  back to the place, whose own list is as it was left. The ring is drawn again only when what it shows changes, and the area exists only
  while it is shown; no timer, no request ([screens](screens/machine-health-dark.png), [light](screens/machine-health-light.png),
  #1280).
- **Second area** (288 px at first; dragged wider or narrower on its inner edge, from 220 px to 560 px and at most 45 % of the window,
  also with the arrow keys, Home and End there, a double-click going back to 288 px; the width is remembered in this browser): what the
  place lists. A button in its head, a click on the current place's icon or Ctrl+B folds it away; the icon bar stays, and a click
  on the place brings it back. Its head has no title beside the labelled icon bar, which names the place under its icon (as does the
  crumb); with icons only, the title names the place (t-4268, from the t-4232 gap audit; notes-199.md). Home: the queue (ADR-0024 Amendment C, S5c, t-11053): Needs
  you (each request and machine asking to join, oldest deadline first, with the asking agent's avatar, a bell when the window does not
  know the agent, how long it waited and the needs dot, t-4362; then agents that wait without one), Review (reports the person may
  decide), Unread messages (the latest five rooms and conversations, each opening Team chat there, then Open Team chat), then Overview
  ([shell-chrome.md](shell-chrome.md#second-area)). Agents: Start; the filter and the project on one row (the project a button, **All projects ▾**, whose
  menu checks the chosen one and counts each project's agents, then Add a project); **Machine · Project · Agent · State** as tabs with
  an accent underline that never cut a word; then the list in flat 40 px rows (groups are titled blocks with 6 px between them, no boxes, ADR-0024 Amendment B S5, each a tree whose one line joins the title and its agents, t-15767, [sidebar-projects.md](sidebar-projects.md); a hairline under the title only where the window is drawn with lines, Classic and more contrast, as Nightfall parts groups by space and tone, Amendment D decision 3; the one in front in the accent tint, no framed cards), which scrolls
  only up and down; a hovered row's Rename and Close cover its end on the row's colour (t-3977, `docs/ux/shell-chrome.md`), first drawing the row's red
  acts-without-asking bolt there, with its tooltip, so it never leaves sight (t-12193). Board: its head holds
  **Add task**, the one primary action, for a shared board you can edit (it opens the new-task dialog over the project's columns,
  t-4357). Escape, Close or clicking outside keeps an unfinished task in this window, and so does a page
  that goes away (a phone drops it while the person is in another app, or a reload; `net/reloadDrafts.ts`). Open the same Add task, Edit task,
  Mark done or Send to review action to continue. Undo returns to the saved fields. If the task changed while the editor
  was closed, copy your draft before undoing it. If a save got no answer, the draft reminds you to check the board
  before sending again; a new task sent again then is the same request, so it is made once. Cancel, Lock or sign-out
  forgets the draft. The dialog itself is not opened again by itself after a reload.
  If the saved copy of a shared board cannot be read, the owner sees recovery actions above the columns.
  Other people who can see that board see a notice that the owner can recover it (ADR-0039 Amendments E and F).
  A Projects group lists the shared boards, then All projects last, each with a second line of its tasks and how many are
  being done ("12 tasks · 4 doing"); a project is named as Home names it (its first open agent's name for it), also in its title, the
  crumb and All projects, though its folder may be named differently on each machine (t-3963). The shown project's head says its agents,
  their machines and how many tasks are done (a ring, too); its agents' faces open Team. One line above the columns (t-16326) has the
  search, the agent and label filters, Columns by, Order, and **⋯** with the machine, role and priority filters; a filter in force
  stays in the line with its ×, then the count and Clear. The shown project's sections are views under its title in the main area (t-10507): **Tasks** (the columns), **Team** (where
  the project dialog offered the Team tab), **Flow** (where its writer runs one), **Workspaces**, and in **More** its **GitHub** and
  **Board settings** (a shared board only, as the dialog had them); views that do not fit move into More, which then names the one chosen
  from it, and a page stays open until Tasks or the project's own row is chosen again. Team chat (t-4360; the list pattern of ADR-0024 Amendment C, t-11057): All messages first, as the list's overview row (every message the window holds, at most 50; the right sidebar's tab shows the 5 newest; its count is the unread, the number the icon bar's badge shows), then Everyone (the owner's page), then the group Rooms, one per project ("Everyone in shop-api", the composer's own target and the one name of the project's channel: a post to `#project` is in its room and its rows say "→ Everyone in shop-api", never the hash; any other channel is listed by its name), then the group Direct, the conversations two agents had alone ("claude · amber and codex · teal"; never a channel post). Each row fits one line, its name cut with an ellipsis and whole in its title, with how many of its messages are unread at its end, else when the last came under it; an agent's unread counts in the room or the conversation its messages came in, never both, so a room never shows a count and opens on "No messages yet" (t-4476); a room and the composer's Everyone name a project as most of its agents' machines name its folder, ties to the first alphabetically, so a project in "rev" on one machine and "desk-rev" on another reads the same in every window (t-4476); a row shows its messages in the main area, and an agent's unread chip still opens the messages written to that agent under a row of its own. With nothing chosen the place opens on the room or conversation the person chose last in this browser while it still exists (All messages chosen by hand stays All messages), else on the room of the project the window is filtered to, else on All messages, so the composer is always there; it never opens on an unread thread, which stays a row with its count, and only a pick is remembered, never this default (t-11596); a message and a row say when as the rest of the window does, "6 min ago", the exact time in the tooltip (t-4500); All messages chosen by hand stays chosen (t-4421). The message list fills the main area until a message opens. Its reading pane appears beside the list on the right, or in place of the list on narrow screens. The room heading shows the room name above its agent and machine counts. The reader shows the subject across the pane under the sender. Back or Escape returns to the selected row on desktop. Reply and archive shortcuts need a selection. Archiving moves focus to the next message, or the previous one at the end. The list has search (`title` tooltip hints), `Mark all read` (only while one of the view's messages is unread), then the filters as chips, All · To me · From me · Needs a reply, which filter whatever is open (All messages, a room or a conversation), and **Show activity**, one switch at the chips' end, off at first (on, it folds start/done pairs into a duration pill); the old folder addresses keep working (`#/chat/to-me`, `from-me`, `needs-reply` open All messages on that chip, `#/chat/activity` with the switch on). Each empty view says what would be in it (no match for the search; nothing written to you; nothing you wrote; nothing waiting for your reply; only activity so far; nobody has written in this room; these two haven't written to each other) (t-11057); grouped multi-part `PIECE` attachment cards, clickable task/hash/path/agent chips, and the composer spanning the list and the reading pane on desktop and inside the reading pane on the phone. In a room it writes to the room's Everyone, and in All messages to the Everyone of the room of the message being read (with no message open or no matching project, choose a recipient first. A draft keeps its recipient); Reply on a message aims it at that message's sender and shows the recipient and subject with a × back to the room, where it goes back by itself once the reply is sent (t-11057). All messages and a project's room also list the rows the right sidebar's Team chat gives the person (t-6613): an accepted task's notice and a flow's message to the person, as plain text, by time among the messages (a notice before a message of the same time); To me lists the flow's messages too, as they are addressed to the person. They are read where they stand: the search finds them by their words, but they are never opened, marked or archived. Team chat starts with the right sidebar folded so the mailbox gets the width. Changes:
  the projects with changes. Machines (t-4271): All machines (how many are online), then each machine in the main area's order with its
  state and how many agents run there; a row shows that machine alone ([dark](screens/machines-side-1280-dark.png), [light](screens/machines-side-1280-light.png)). The main area's head ends in **Add a machine** (t-5295), Home's first-run words, which unfolds Home's join steps under it ([dark](screens/machines-add-1280-dark.png), [light](screens/machines-add-1280-light.png)); it is the owner's, so a guest or a viewer does not see it. Usage: a filter, All plans (how many, and how many at 80 % or more), each plan, then each project.
  Settings lists three groups, **This window**, **You** and **Your Agora**. Its sections start with **Applies to**.
  Only available sections appear. [Settings](settings.md) lists them and the addresses that open them.
- **Right sidebar** (t-3974 part 1, the maintainer's request; [shell-chrome.md](shell-chrome.md#right-sidebar)): a panel in a column of its own beside the main area, never over it. Open, it has the subject's title and a close button, a row of
  icon tabs (Needs you, Changes, Projects, Team chat, Clipboard and Usage, Alt+Shift+1 to 6, the counts on Needs you, Changes and Team
  chat; ADR-0024 Amendment C, 2026-12-19, t-11613), then the subject, at the width
  dragged on its inner edge (320 px at first; a double-click resets it). Closed, a 44 px rail of the same icons stays; one opens it
  on that subject, and the top bar's switch beside Lock opens and closes it.
  - **Remembered:** the subject and the width in this browser. Open or closed is remembered per place (t-4267): Board and the Office
    stay folded once the person folds them there. A place with no choice keeps the default, open; a window under 1280 px starts with it
    closed.
  - **Phone:** has none.
  - **Needs you tab:** never repeats what the window shows (t-4267, UI round 3). On Home, whose list is the queue, the sidebar has no
    Needs you tab; it starts open there again (the maintainer's Q5, t-11691; t-11053 had folded it) and the person's own choice wins:
    it opens on the next subject, without changing the one this browser saved (t-5470). On Home it opens as a quiet "Changes ·
    Finished" column, its subjects one click away behind the top bar's panel icon (ADR-0024 Amendment D, move 2;
    [shell-chrome.md](shell-chrome.md#right-sidebar)). A report that waits in Review is not a request, so it is no card there and does not
    count, but the tab does not say "All calm" over it: one line, "One review waits for you", leads to it on Home (t-17060).
    Its cards follow Home's rule (t-4475): Allow only beside a request read whole there, else **Review**, which opens that request on
    Home, and **Deny** ([approvals.md](approvals.md)).
  The panes keep at least 480 px (t-4132): while they would not, the sidebar folds to its rail by itself, and the rail's open button
  says "Folded to give the panes room"; it opens again by itself once the window has room, unless the person closed it, and opens
  anyway when the person asks. The second area's drag then stops at the width that keeps the 480 px beside the sidebar as shown.
- **Main area:** the place's view. Home shows what its list chose (t-11053): the Overview is the fleet console without a request card, its
  agents under four headings by state, each with its count: **Needs you** (only while Home's list is folded; open, the list holds them
  and the head's "N need you" opens the first: the maintainer's (b), 2026-12-20), **Working** (an agent that waits is not counted here, as the
  status bar does not; drawn as Working cards, docs/ux/shell-chrome.md), **Finished or failed** (only while Home's right sidebar is not its quiet column,
  which holds them: ADR-0024 Amendment D, move 2) and **Stopped or idle**, most urgent first inside each, an empty group left out (ADR-0024
  Amendment B, K6; `homeGroups` in `net/fleet.ts`); a report shows its task with the Board's Read report, Accept and Return to Backlog; a machine
  asking to join, its card; a request is
  shown as the page, else the one that expires first (t-4271, t-4418, `NeedsRequest.tsx`): the ask as its title, the agent's
  machine and project with "asked N min ago" and the time left under it, then one card across the width in the main area's card tone (surface-0), always in the base colours whatever a theme says (ADR-0113; ADR-0024 Amendment B S5), with the agent's full request open (an edit whose input is one edit tool's whole
  shape is drawn as the lines it removes and adds instead, from that input only, with the input as it came one click away; t-4362), then Deny, Allow always where offered and Allow, a start or a switch as Review shows it, with
  the answer rules of every request card (docs/ux/approvals.md; T44; [dark](screens/needs-page-1440-dark.png), [light](screens/needs-page-1440-light.png), 1280: [dark](screens/needs-page-1280-dark.png), [light](screens/needs-page-1280-light.png)); under a request or a report, a quiet Working list of at most five agents in the card's column; with none waiting, the first report, else the Overview; Agents is the panes; Board is a project's columns: the one chosen, else the one last opened there, else the first, named in
  the crumb (t-4270) and in its title with its task count, its bar holding only the search (t-4357); its columns sit on the main area's surface as titled groups with no frame (a head with its hairline, the columns parted by space; in Nightfall each column is a faint tinted surface, the card tone at a quarter over the canvas, with no frame and no head hairline, ADR-0024 Amendment D slice N2e-4, and both come back with more contrast or forced colours), and its tasks are Home's cards (ADR-0024 Amendment B S5; high contrast brings the frames back), and All projects every board with the ones other people write; Team chat shows the chosen room's,
  conversation's or agent's messages under its head, oldest first, with the composer under them (t-4360; its head's title is the page title's size and wraps to two lines rather than cut the name, and an open message's head and its actions are one block under one hairline, its thread's rows parted by tone: ADR-0024 Amendment B S5); Changes is today's panel under a head ("Changes · 2 agents · 5 files", the chosen project by its name; t-4422), each agent's or shared folder's change one of Home's cards holding its row and its files (ADR-0024 Amendment B S5; the right sidebar's Changes tab keeps plain rows), and Office is
  today's panel. Machines starts with a head ("Machines · 2 of 3 online", or the chosen machine with its system, its state and how many
  agents run there). All machines puts **Update machines…**, **Update all agents** and **Add a machine** together in its heading,
  wrapping when space is short. On a phone the machine card gives **Manage** a full line above **Start an agent here** and **New terminal**.
  All machines (ADR-0024 Amendment C, S3) then shows the lines about every machine the Machines page
  had above its cards (Update all, the release line, what is left to do as administrator, requests to join,
  standby), and three tabs: **All**, **Plans** (Usage's All plans) and **Map** (the map, flat or 3D by its
  own switch); a chosen machine has **Overview** (its resources and agents), **Updates** (update, restart, workspaces cleanup, agents'
  updates, forget), **Permissions** (flow, typing, take over, helpers) and **Settings** last (name, ID, agent settings, frame colour),
  each drawn by the same parts as the old Manage page, with its dialogs. The item is the machine's id then its tab (`<id>/updates`;
  Overview is the id alone), or All machines' tab (`plans`, `map`; All is none); the address is `#/machines/` and that item, one
  module for both (`shell/machineItem.ts`). **All** keeps Machine health's needs-a-look, fine, no-figures and offline groups; only a
  sole fine group has no heading. Its rows show the machine's linked name, system and short last-heard time (the full wording remains in the
  tooltip and for screen readers), agents, up to two projects and CPU, memory and disk. Five machines fit at 1440 × 900 with every
  inline detail closed. The name opens the complete machine page with one press. Blank row space is a separate keyboard disclosure:
  it shows up to three agents using the most CPU, their held readings, all projects, version, connection and the existing action
  buttons. **+N** projects opens that same detail; **All agents** opens the full table. Disclosure makes no new request. Update,
  pause, restart and cleanup keep their existing questions and conditions; **More** keeps the existing menu and an offline machine's
  Forget question. Narrow windows stack the columns; the phone keeps its machine page. A host with machine parts but without the
  optional `ShellHost.machineList` keeps the previous Health rows. A place host without the machine parts (`ShellHost.machine`)
  lists one machine per row, each one of Home's cards (ADR-0024 Amendment B S5) (the one chosen in its second area alone) (the hub's first, then a standby, then online before offline), its facts and gauges at
  the start and its open projects, agents and terminals at the end, with Manage opening its page. Usage's All plans starts with the online plan closest to its limit, its fullest fresh window and reset time,
  and the agent with the most reported tokens since each agent started. A missing reading leaves that summary out. At 80% a plan
  turns amber, and at 100% it turns red. The page shows, under a "Plans" head with
  their count as Home's groups have (ADR-0024 Amendment B S5), one card per plan on Home's card surface, with its windows as the tools last
  reported them (ADR-0091; a cell keeps its percentage with its sign and says its reset short, "Resets
  Sun 3:58 PM", with the long form in its tooltip, t-4422), the agents on it and where it is signed in, then tokens by project (since
  each agent started; no money), the fullest contexts and each machine's subscription accounts (its default login, ADR-0149; t-10475). The
  right sidebar's Usage tab and the phone's Usage draw the same page. A project shows its plans' reports, its agents, and **Plans it may use**: one
  chip per plan, saved when pressed (ADR-0156) and read-only without the owner's key. Settings shows one section at a time.
  Both `#/device[/<section>]` and `#/settings[/<section>]` open Settings. The theme gallery, the plugin catalog
  and the owner's Activity log open there too. Notifications has no Card/Banner choice, since under the shell no card or banner opens.
- **Top bar:** the mark (opens Home), where you are, the search and command field, the connection only when it is not live (its
  Retry is in the offline banner, t-5390), and on the right three quiet icons: **More ⋯**, the right sidebar's switch and Lock
  (ADR-0024 Amendment D decision 4 and move 3, slice N2c; before it, Tools ▾ and Choose theme sat before More, t-3974). More is always
  there: **Preview** (while one exists), **Layout** (presets, Save, Save as, Rename, Delete, Import, Export, Reset, Maximize or
  Restore), **Tools** (Terminal, Changes, Files and the other tools, beside the focused agent) and **Choose theme**.
  The Office, Settings and Machines are places of the icon bar, so the top bar does not repeat them (t-4268). Preview, Tools and
  Layout open the Agents place first, where the panes are, and so does a tool the command palette asks for or a terminal started
  from another place, once it is there (t-11999); already in Agents, the window stays as it is. The search stays centred; when the
  right side does not fit (measured, whatever it holds) the connection becomes a dot (docs/ux/shell-chrome.md).
  Where you are reads place › the second area's choice › item, each part but the last a link (t-3845): Agents › the project › the
  agent (the project is the chosen agent's own, else the project the list is narrowed to; it narrows the list again, and Agents alone
  shows every project), Home › the chosen request as its card names it ("claude · amber wants to change a file"), the report's task or Overview, Machines › the
  machine, Usage › the plan or the project, Board › the project, Team chat › the room, the conversation or the agent, Changes › the project, Settings › the section
  the main area shows, also the first one when none was chosen (t-4268). It takes the room beside the search before it cuts anything (the search narrows first, down to 15rem, and stays
  centred); then the item is cut first, down to a few letters, then the middle parts, which keep a few letters too; the place's word is
  never cut, and a short name holds no empty room after it.
- **Menus** (one component, `layout/Menu.tsx`; [shell-chrome.md](shell-chrome.md#the-one-menu), t-3977): a row may have an icon in a
  first column that the list keeps for every row once one has it, the key the person has now for its command at the right (from
  Settings › Keyboard; none when it has none), a short reason under a disabled row (also its description), the danger colour (Delete,
  Reset, Close agent; closing a pane or a tab is not, its agent keeps running) and a heading above a group. The pane, tab and agent menus,
  Tools, Layout and More use them. A chosen option has a check. Hover is `surface-2`, the keyboard's row the accent tint with a
  quiet accent line, pressed a stronger tint. Arrows, Home, End, Esc and submenus as before; a letter typed goes to the next row starting
  with it. On a phone (the phone's width) a menu is a sheet from the bottom with its title, no
  shortcuts and, on touch, 44 px rows, over a dimmed screen that closes it.
- **An agent's own character:** **Choose character…** in its menu opens a preview with 24 named characters or 41 emoji. The character palette scrolls within the dialog on a phone; Save and Cancel stay below it. On a very narrow phone it uses three columns and wraps names within their cards. Reopening brings the saved choice into view. Save applies it to that agent in lists, tabs, conversation, board and Office, and keeps this person's choice the same across their devices (ADR-0140 Amendment A). Cancel or Esc discards the draft. **Its kind's own character** follows the kind; **Use the general look** returns to the general Logo / Character / Emoji preference. A window reads changes at sign-in, when it becomes visible, gains focus or reconnects. Two devices left visible and focused keep their last read until one of those events; there is no continuous refresh. The general preference stays on this device. An older hub keeps the personal choice in this browser without an error or repeated requests; safe mode does not sync. Reset is shared too, so another device does not bring back a removed choice. Unknown safe IDs and extra fields survive, newer formats are left untouched, and changing the signed-in person replaces the previous person’s cached choices. The agent's name, assigned colour and state ring keep their existing meaning.
- **Status bar:** live facts only, each a button opening its place, with a focus ring and a name that says it in words: "2 of 3 machines
  online" → Machines; then, while not zero (t-3977), "4 working" → Agents, "3 need you" in the needs colour → Home, "8 unread" →
  Team chat; work in progress the person started, one at a time with "+N" (its tooltip lists them all, t-3845): "Installing Claude Code
  on Laptop…" from this window's install until the machine's finished event (→ Settings › Agents), "Updating Build server to 0.3.59…"
  while the machine reports its update's stage, not an update its own policy started (→ that machine in Machines), "Handing on Parser
  to Desk…" from this window's hand-on until it is answered (→ that project's Board, t-4140), none once too old to still be going; at the right, while a plan is at 80 % or more, the fullest one named with its percentage and when that window resets,
  short as Usage says it ("team-max 84 % · resets 12:08 PM", "+1" for each other plan near its limit; its tooltip names the window and
  the long form, "Resets in 1 h 20 min (12:08 PM GMT+2)", t-4479) → Usage with that plan chosen
  (t-3845); then a failed forget, public reach, plugins and safe mode.
- **Offline** (t-4151, t-5390): while the link is down the top bar says **Offline** (its sentence as the tooltip, so the bar never
  wraps), the status bar says **Offline · last seen** and the time, and no machine's dot is green. One calm card over the Agents list
  says the agents keep running on their machines and the time this view is from (when the link went down), with **Retry**; Home's
  banner has its own. Retry is offered there only, never again in the top bar. The list's rows and the panes are dimmed; the list's
  filter, project and grouping tabs are not, as they still work on the last-known list (t-5500). A chat agent's pane keeps the last
  conversation the window had when it is drawn again (another place and back), and takes what the agent says once the link is back.
  An agent's helper permissions, and those a machine keeps on the Machines page, stay as they were last read, with **Revoke** disabled
  under the same tooltip; nothing says they could not be read, since the window cannot ask. Back live they are read again (t-5476).
  An agent's state reads as last known while the link is not live (offline or connecting, so a retry never makes it blink): the Agents
  list says the state alone ("Idle", not "Idle · 7 sec"), a pane drops its running time and a chat's state its "· 3 min", and Home's
  agent cards are dimmed like the list; a request card and the counts are not. An ended agent keeps when it ended. Back live, every age
  returns at once (t-5483).
- **Agora was updated** (t-5444, t-5959): after the window reconnects it checks whether the hub still has the web bundle it loaded.
  A missing bundle shows **Reload** at the right of the desktop status line, leaving the project controls uncovered and the
  terminal the same size. The full sentence remains the accessible name. On a phone, in a window without a status line and
  when a draft needs attention before reloading, the full notice appears below the top bar. On the phone it takes its
  own space above the page so project tabs and terminal lines stay visible.
  The notice stays until closed or reloaded, and is hidden
  while disconnected. A part that cannot load still offers Reload in place. Both Reload buttons ask before losing
  a folder left in Add a project, or unsaved edits in flow setup, Plan limits or Import pack. **Keep editing** has focus.
  Escape keeps them. These edits stay in memory only; a task's words are kept over the reload, so it does not ask for them. The browser’s own reload does not ask.
  A dialog whose code does not come says so in a small dialog: its name, that nothing was changed, and **Retry now**, which brings
  the dialog itself without a reload. It closes with Escape. A QR code says it in its own square; the address stays beside it.
  An error that no part of the window caught shows "Something in this window went wrong" with **Reload** and **Back to Home** in place of an empty page;
  drafts are kept as for the other Reload buttons, and nothing reloads by itself (t-19513).
  A window whose first files do not come while it opens asks the hub before it says why. The hub does not answer: "Cannot reach your Agora", a new
  try after 3 seconds, then less often, at most every 30 seconds and not while the page is hidden, and at once with **Retry now**, when the
  page is seen again or when the browser says the network is back; the window opens without a reload. Another build: "Agora was updated" with
  **Reload**.
  The same build, and the files did not come twice: "Something in this window went wrong" with **Reload** (t-19524).
  When sending text in Agent Chat takes 1.5 seconds, the composer says it is waiting for delivery confirmation.
  The text stays editable and Send waits for the result. Image sends show their own progress.
  Reload keeps unsent Agent Chat and Team chat drafts in the
  same tab, and waits for an in-flight send to settle. A page that goes away by itself (a phone drops it while the person is in another
  app, or the browser's own reload) keeps the same drafts of the open composers, and an agent's message still on its way with them;
  waiting images within the limit of [image paste](image-paste.md) (t-13424, `net/reloadDrafts.ts`). If the page leaves before a Team chat post gets its answer,
  the same tab keeps a read-only copy among the ten most recent texts left behind, space permitting. The composer checks recent
  history for the person's own words in the same project and to the same recipient. A match can be an earlier post.
  The person can open or dismiss the copy. The window never puts it in the send box or resends it. Lock and signing in again forget them. When only a part's stylesheet does not come, the part is drawn and the stylesheet is asked for again by itself: a few times, and once more
  when the connection is back (t-19508, `net/lateStyles.ts`). On another build it is not; the notice stands.
  The notice never takes the keyboard (an update is not the person's act). From a terminal, which keeps Tab, the command palette's
  **Go to the notice** (Ctrl+Shift+K reaches past a terminal) moves the keyboard to its Reload (t-6414).
- **Copy refused** (t-6414, t-6417): a copy chosen from a menu (a pane's ⋯ Copy agent address and Copy agent name, a card's Copy task
  id, a Team chat message's Copy text, a machine's Copy machine ID, a file's Copy path, the right-click Copy and Copy link), the palette,
  the trust command's Copy, or a terminal's copy key and Copy (t-6420; its copy on select stays silent, the selection still there to
  copy), where nothing else says it, that the browser refuses (the clipboard API and the copy command alike) shows one quiet notice in
  the same place and look:
  "Your browser did not allow copying. Select the text and copy it yourself." with the text, selectable, and Close. The focus moves to
  the text, already selected, so Ctrl+C copies it, and Tab reaches Close next; Escape or Close takes it away and gives the focus back. A
  new refusal replaces it, a copy that works closes it, and it stays until then.
- **One home for a request:** under the shell the attention card and banner (`AttentionLayer`) do not open; a request is a row of Home's
  queue, its page there, and its counts. A machine asking to join and the address card still open; the tab title, the app badge and
  a notification in the background still count. Clicking that notification opens Home with the request chosen (an agent
  that waits opens in Agents, a machine asking to join on Home), and the palette's Home goes to the Home place. A page that does not draw
  the shell (My machines) keeps the card and the banner.
- The window remembers the place, its item and the bar's form in this browser (`agora.shell.place`, `agora.shell.item`,
  `agora.shell.bar`). Motion uses the motion tokens and stops under reduced motion; none runs in the terminal.

## Project specialists

In a project's **Team** tab an owner can save up to 32 specialties. On a new single-machine project without
a board writer, choose a leader or give an agent a built-in role first. **Project specialists** appears once
the machine keeps the team. Shared boards can offer it from the start. Choose a badge, a name, a base role and
instructions. Leadership remains unique. The picker on each card lists running members whose base role matches.
Remove an existing assignment before moving that agent to another specialty. An assignment ends with the run.
Unsent edits stay in this window when you leave Team. Return to the same project and machine to continue. If the
specialty changed or disappeared, copy your instructions before choosing Undo. Undo shows the latest version if
available. Cancel, Lock, sign-out or reloading the window forgets the draft.
While Save is waiting for a reply, the instructions stay available to copy. If the save is refused, editing resumes.
Editing or removing a specialty clears its assignments. Change the base role only after removing the assignment.

The owner can reuse the brief at [agent start in a flow](flows.md). Assigning a specialty does not type into a
running terminal or change permissions. A local board with specialties must keep them locally until a compatible
handover is available. See [the catalogue protocol](../specs/specialists.md).

## Browsing folders

![The folder explorer, dark](screens/start-browse-dark.png)

Under the working-folder field three tabs are the ways to a folder, one shown at a time: **Known**, **Browse** and **Clone a repository**.
**Browse** shows the machine's folders as a small explorer (`directory.list`, ADR-0053; it starts in the typed path, else the home folder).
Its bar has the way up, the home folder and the path, each part of it a button; a click opens a folder, a Git project is marked, and the
field above names the folder shown, so **Use this folder** takes it as if it had been typed (the machine still resolves and shows it
before anything starts). The list is one tab stop: the arrow keys move, right opens, left or Backspace goes up and lands on the folder just
left, a letter goes to the next name that starts with it. A machine without the command has no Browse tab.

**New folder…**, the **+** at the end of that bar, makes one folder inside the folder shown and steps into it (ADR-0171). **Clone a
repository** is a short form: the address (`https://…`, `ssh://…`, `git@host:owner/repo` or GitHub's `owner/repo`), the folder
to clone into (the one being browsed, or the typed path), a folder name (the repository's name when left empty), a branch (the default one
when left empty) and **With submodules**. The machine clones with its own Git sign-in; the form shows git's progress line and a bar, and
**Cancel the clone** stops it. When it finishes the dialog goes on with the new folder chosen, as if it had been browsed to; a refusal or a
failure is said in words (an address with a password in it, a name already there, a host the machine cannot sign in to). A clone still
running when the page is reloaded is shown again, as it was asked, with its progress and **Cancel the clone**, when the dialog is opened
on that machine (t-6143); one that ended unseen meanwhile is dropped when Cancel finds it gone. Each choice shows only when the chosen
machine offers it (its policy can switch either off), and only to people who may start an agent there, never a viewer.
Screens: `docs/ux/screens/start-new-folder-*.png`, `start-clone-*.png` (`scripts/screenshots-start-clone.mjs`).

## The side panel's lists

![Team chat, dark](screens/panels-redesign-team-chat-dark.png)
![Team chat, light](screens/panels-redesign-team-chat-light.png)
![A message read in full](screens/panels-redesign-team-chat-reader-dark.png)
![Team chat on a narrow window](screens/panels-redesign-team-chat-phone-light.png)
![Changes, nothing yet](screens/panels-redesign-changes-empty-dark.png)
![Team chat, nothing yet](screens/panels-redesign-team-chat-empty-light.png)
![Usage, nothing yet](screens/panels-redesign-usage-empty-dark.png)
![Usage](screens/panels-redesign-usage-light.png)
![Shared tasks and files](screens/panels-redesign-shared-tasks-dark.png)

More sizes and themes: `screens/panels-redesign-*` (desktop and narrow, dark and light).

- **Titles:** the panel's name is a 16 px title and a group inside it (Usage's **Plans**, **Tokens by project**, **Subscription accounts**) a 14 px
  one, both in sentence case: no tiny uppercase labels in the panel.
- **Team chat** (the agents' messages, the mesh; the rail's Messages subject is named Team chat, as the UI vocabulary says): one row per message with the sender's avatar (its colour and the first letter of its
  kind; a neutral one for a sender this window does not list), the sender in bold, "to" the recipient, and how long ago on one line;
  the text under it is cut to two lines. **Show all** appears under the text when the two lines cut it, beside the machine of a message
  between machines and "via" the machine for a copy only another machine recorded ("reported by" it in the tooltip), as tags. Tags
  are never cut: they move to a line of their own when the row is narrow, and so do the first line's recipient and time (t-4240;
  `docs/ux/screens/team-chat-sidebar-*.png`). A post to a channel is one row "to #channel",
  its text without the `[#channel]` the copies carry, however many agents on however many machines it reached; copies only one
  receiving machine recorded fold into one row that keeps its "reported by", and they never fold with another machine's. The whole
  row is one button: a click, Enter or Space opens the message in full in a reading view (sender, recipient, time, tags and the whole
  text with its line breaks); Esc or Close
  goes back to the row, and the panel stays open. Agent text is untrusted data: it is drawn as plain text only (never HTML or markdown,
  no clickable links), without control or bidirectional characters, in the rows and in the reading view. A window that opens, reloads
  or reconnects shows the recent messages from the hub (ADR-0103: up to 50); a person given a project sees its recent messages from
  before the grant too, as they see its board and agents, and only the messages an agent of a project they were given sent. The end of
  the list says that older ones are neither shown nor searched. The open message shows every character that was sent (`src/**/a.ts`, a
  whole commit, a UUID); a commit, a task or an agent in it is a link only where it opens something, and a bare `agent-7` is the one on
  the writer's machine. Activity, hidden until Show activity, is a short announcement that a run began or ended, never one with a
  result after it (t-13509).
- **Writing in Team chat (t-3741):** the owner's and a member's window (never a viewer's) has a composer under Team chat while the hub
  offers it: **To** (everyone in a project, or one of its running agents, by project, in the window's own menu as **All projects**
  is, with each project's name heading its agents; t-4240; in a Team chat room its Everyone, and none for a room no running agent is in;
  the first keystroke keeps the draft's target, so choosing another room never sends it elsewhere, and a target gone meanwhile sends
  nowhere until another is chosen, t-4360; a draft not sent is kept in memory while its composer is not shown, by place and by the room
  of the project it is for, with its target, until it is sent or the window signs out, F518903), the text (Ctrl+Enter or Cmd+Enter sends, at
  most 4096 bytes), a line that says what the agents do with it ("information, not an order") and then what became of the post ("Sent
  to 2 agents", "Nobody got it", or why it was refused, in words), and **Send**. The post is one row from the person (their name, or
  **You** for this window's own posts) with a **Person** tag, "to everyone in" the project or to the agent; a post to everyone counts
  for each agent of the project (their unread chips open it; the chip's count is the agent's own inbox, but Team chat opened at an agent
  also lists a post to everyone that did not reach it, as when its machine runs an older version; the composer said how many agents
  got it when it was sent); a post that reached nobody also says **Not delivered**. The hub decides who may write to whom and gives each agent its copy as information. Sending the same draft again after a
  lost answer is the same post, never a second one. Screens: `docs/ux/screens/team-chat-post{,-sent,-phone}-{dark,light}.png`
  (`scripts/screenshots-team-chat-post.mjs`).
- **Empty lists** (Changes, Team chat, Projects, Usage, and the layout's panels that show them) all use the kit's empty
  state: an icon in a tinted chip, a short title, one line on what will appear. Usage's own empty state names the plan limits, so no
  second note sits under it; plan limits a tool did report still show.
- **Projects** lists known projects with task and machine counts. Projects that share a name also show their project identity.
  Select a project to open its task board. The **Workspaces** tab shows its folders across machines, locked files and project identity.
  The **GitHub** tab shows the project's open pull requests, issues and checks once a machine tracks its repository (ADR-0141).
  If the window cannot read the page while connected, **Try again** rereads the hub's copy. It does not request a new GitHub check.
  While no machine tracks the repository, the owner's tab asks each of the project's machines that can read GitHub through its own `gh` login which repository its
  folder names, and lists them, each with **Connect with <machine>'s GitHub login**, its repository and whether it is private, or
  why that machine cannot (its GitHub CLI is not logged in, its remote is not GitHub). Connect signs that machine, project and
  repository; the machine checks them again before it writes (ADR-0172). Without such a machine the tab says the two ways to connect:
  `gh auth login` and `agora node github connect` on the machine, or a GitHub App. A tab read this way says "Read through <machine>'s
  GitHub login, read only", and offers no GitHub actions. The owner's tab offers **Disconnect** there (t-6435): it asks "Stop
  reading <repository> with <machine>'s GitHub login?", says nothing changes on GitHub, and, with **Keep it** first, removes the
  binding on that machine; the tab then reads the project again. A GitHub App binding is never offered this.

  In the GitHub App action editor, unfinished text stays in this window. Reopen the same item on the same repository
  and machine and choose the same operation to continue. Only the text comes back. No action is approved or sent.
  If Save draft got no answer, check Action drafts before saving again. Cancel, Lock, sign-out or reload forgets the text.

  ![The GitHub tab's connect through a machine's gh login](screens/github-connect-dark.png)
  ![A GitHub tab read through a machine's gh login, read only](screens/github-read-only-light.png)
  ![The owner's Disconnect of a read-only binding asks first](screens/github-disconnect-dark.png)
  Owners can use **Board settings** on projects with task review enabled to configure accepted-task notices and idle-agent pickup.
  Closing the dialog returns focus to the project row.

## Closed agents

![A closed agent's summary](screens/window-closed-dark.png)

An agent whose process is gone moves from its folder to **Closed**, below the machines, with how long ago it ended; a failed one is marked. Opening it shows a summary (how it ended, when, for how long, folder and branch, files left behind with Review/History/Files, tokens and cost), **Start an agent** on this machine and **Remove from the list**. **Clear closed** removes them all. **Remove from this list** is remembered in this browser only; **Remove for everyone** asks the hub to forget the agent (`agent.forget`, ADR-0053): every client stops listing it, while its earlier events and its cost stay in the hub's record. A hub without the command answers with an error and the agent is only hidden here.

**Close agent** ends a running agent of any kind (the same `agent.stop` as `agora agent stop`, no new message): in the **⋯** menu of its row in the agent list (shown on hover or keyboard focus on the row or the button, in the order row, pencil, **⋯** for Tab, always on a touch screen), in its pane's **⋯** (last, in the danger colour; t-3977) or the full-size header's, on the phone's agent screen, in the command palette ("Close agent: name", which opens the agent and asks there), and, in a chat agent's message box, by typing `/exit` or `/quit` (never sent as text; if the agent offers a command of that name, that one is sent instead). It asks first, in the kit's dialog (audit B15, #1070): a red icon chip, "Close name?", "Ends this agent. Its conversation stays in the closed list until you remove it.", plus "It is working now: the current turn will be lost." while the agent works or waits for an answer; then **Keep it running** first, with the focus (Enter keeps the agent), and the red **Close agent** last. One click on **Close agent** is enough for an idle agent; **Keep it running**, Escape and a click outside close the dialog and nothing else (Escape never reaches the pane, list or panel behind it). The target is always the agent of the clicked item, one confirm at a time, and one dialog even when the agent is drawn in two panes. It is built from kit parts (the kit's ConfirmDialog, #1056, has no busy or error state). Screens: `docs/ux/screens/close-agent-{dark,light}.png`, `close-agent-working-{dark,light}.png`. A refusal shows its reason from the error code (not allowed, the machine's policy, a permission that is still needed, offline, ...) and the agent keeps running; after a close the agent is in the closed list with the usual **Remove from this list** and **Remove for everyone**. It is a different control from **Stop turn**, which only ends the turn.

**Terminal | Conversation** (ADR-0168, ADR-0186) is available for running terminal agents. The pane strip has
**Conversation** beside **Terminal** ([shell-chrome.md](shell-chrome.md)), and the full-size header a **Terminal | Conversation**
switch after the name, starting on the terminal. Without a structured reader, Conversation opens **Terminal history**.
This is a read-only snapshot of retained scrollback. Search covers all loaded rows, with paging and manual refresh.
It can be incomplete or empty for a full-screen application. The Terminal tab returns to live output.
While switching, a relay keeps this viewer's size in effect without rendering or accepting input.

When the machine publishes `chat.transcript.v1` and the kind has a `[transcript]`, the chat view has a composer which types into the terminal
under the same grants; the terminal's requests stay where they were, and the header keeps the state in both views. Switching
restarts and resizes nothing. Returning to Conversation on the same connection restores an unsent personal draft.
Prepared plugin messages and submissions already in flight are excluded. A chat agent's composer keeps its unsent words and waiting images
the same way, per agent, when it is drawn again: the window crossing the phone width, or another agent opened and this one again (t-11898).

**History** opens a snapshot of the loaded questions and replies. Search and the timeline move through these messages
while live updates continue behind the dialog. Load earlier pages before opening History to include them. Pages that were loaded stay when the
link breaks and comes back; where too much was said meanwhile for them to join, **Load earlier messages** is offered again (t-17828). The context ring in the header opens usage, including token counts, elapsed time while connected,
plan limits and reset times, and the machine's processor and memory readings when available. Without a context reading the button is a gauge.
The pane menu offers **Conversation history** separately from the repository's **History**. In the full-size view **Choose theme** is in ⋯.
**Search this conversation** (t-16198), the magnifier beside History, opens a row under the header: a field, the count of matching messages
("2 / 7"), previous, next and close. It looks through the questions and answers this window holds, drawn or not, an answer both as it is
written and as it reads, and starts at the match nearest above what the reader has in sight. Every match is marked in the text and the
current one stronger; a message whose match has no place in the drawn text (a link's address), and every match in a browser that cannot
mark, is framed instead. Enter and Shift+Enter go on and back, Escape closes it. Nothing older is read by itself: "Search older messages"
reads one page per press. A match the reader is on stays theirs when messages arrive. Typing does not draw the log again.
**Your questions** (t-16198), from two questions up: thin bars beside a wide conversation, one for each message the person sent, at most
24 (more share a bar). The one being read is the accent's, the one pointed at or focused says its first words, its time, its steps and how
long it took, and a press goes there. The bars are one Tab stop; the arrows, Home and End move inside. They stand only where the pane is
at least 900 px wide with room beside the column, never over text, and never on a touch screen; elsewhere a button in the header, and on
the phone the agent's menu, opens the same questions as a list, with "Load earlier messages" where there are any. The line the machine
types into a terminal agent about waiting messages is not a question of the person's, and is not among them.
**+** beside the message box adds images, opens the agent's commands and holds **Large editor**, which makes the box taller and shows a
character count. The box does so by itself while the text is longer than eight rows; **Small editor** in the same menu makes it small again.
**@** at the start of a word (also **Add a file name** in **+**) offers names of files: first those this conversation named or changed, then
the agent's folder, one folder at a time. The arrows move, Enter or Tab takes the row, Escape closes. The message gets the name only
(`@src/cart.ts`, in quotes when it holds a space), never the file. A file its machine keeps private is not offered, and a name that starts
with a dot only once the dot is typed. It does not search the whole repository.

Screens: `docs/ux/screens/terminal-chat-{dark,light}.png`, `terminal-chat-start-{dark,light}.png`,
`terminal-chat-focus-{dark,light}.png`.

**Copy last reply** (ADR-0150) shows the text of a terminal agent's last reply, the agent's words after the person's last message
(no thinking, tool calls or tool output), read by its machine from the session file the agent writes: first in the **⋯** menu of its
row, pane, full-size header and phone screen, and in the command palette ("Copy last reply: name", which opens the agent first). It is
offered only where it works: a running agent whose machine publishes `agent.last_reply.v1` and said its kind has a reply reader
(`AgentKind.last_reply`, from the manifest's `[reply]`); every role sees it (the text is what they could read on screen). A dialog
titled "Last reply of name" says its size (lines and characters), shows it whole in the clipboard offer's wrapping, scrolling preview
with the same notes (each pasted line runs as a command in a shell; a last line break runs it at once), says when the machine cut it at
256 KiB, and copies only on **Copy** (then closes; **Close**, Escape and a click outside copy nothing). A reply that holds a control,
invisible or direction-changing character (outside an emoji sequence such as ✔️, 1️⃣ or 👩‍💻, which is kept) is shown with those
spelled out and has no **Copy**. No reply yet, a kind without a reader,
an offline machine and the rest are said in words. Screens: `docs/ux/screens/last-reply-{dark,light}.png`, `last-reply-menu-{dark,light}.png` (`scripts/screenshots-last-reply.mjs`). In the terminal client it is
Shift+R on the selected agent (`agent.last-reply`): the same text whole-screen, `c` copies it through the terminal (OSC 52).

**Rename** gives an agent a name of your own. On a narrow touch sidebar, use the arrow to open the row, then choose
**Rename**. The **⋯** menu is beside the up arrow. The number sits on the second line to leave the first line for the name.
On wider touch rows the pencil and **⋯** stay beside the name. With a mouse or keyboard, use
the pencil beside its row in the agent list (shown on hover or keyboard focus). Tab visits the row, pencil and **⋯** in order. **F2** on the row also opens the field with the name selected. Enter or leaving the field keeps the
new name, Escape keeps the old one, and an empty field gives back the automatic name (kind · colour), which stays in the field's
placeholder and in the row's tooltip ("Backend fixer (claude · amber)"). The name is one line of plain text, at most 40 characters. It is
shown wherever this window names the agent (the list, tabs, tiles, cards, the team chat, the board, "started by"), and it is the
person's: kept in this browser (`net/agentNames.ts`) and, through the hub, the same on their other devices (ADR-0140,
`net/agentNamesSync.ts`: the phone shows it at its next read, when it signs in, comes back into view or its link comes back; a cleared
name is cleared there too). The hub keeps it as the person's own opaque value and never reads it, so machines, other agents and the
terminal client keep the automatic name; an older hub keeps nothing and the name stays in this browser. Screens: `docs/ux/screens/agent-rename-{hover,field}-{dark,light}.png`;
Other windows in the same browser pick up a rename on the storage event. Before editing a name, an account grouping, a project
or a frame colour, the window reads the latest stored list so an edit elsewhere survives even if that event has yet to arrive.

`scripts/e2e-agent-rename.mjs` checks it in a real browser.

## My machines

![My machines](screens/machines-redesign-list-dark.png)

`#/machines` (**My machines**, redesign PR 9) lists every machine your Agora knows as a card, built from the widget kit; nothing on it
moves by itself (the old diagram with animated links is gone):

- **Header:** one line on what the page is and **Add a machine** (the primary action). It shows the steps: allow a new machine to join
  (the existing switch for new machines, which only its own button opens, for 10 minutes), run `agora join` on that machine, and approve
  here only if the two numbers match. Only the owner sees the add control.
- **A request to join** (ADR-0065), when there is one, comes next as a request card in the "needs you" tint: who asks (name, system and
  address, each on a row of its own, so a chosen name cannot pass for an address), the number in two groups of three in the 28 px display
  size, then **Deny** and **Numbers match…**. The second press, **Yes, they match**, works only after the question has been up for
  half a second, as everywhere else. On this page the request is shown in place, so it does not also float over the window.
- **Your Agora:** a strip with four counts: machines online ("2 of 3"), agents running, how many need you (amber only above zero) and the
  memory Agora uses on all the machines.
- **A machine online:** its system as an icon tile, its name, "Linux · 0.3.35 · heard 4 seconds ago" (ADR-0070), an **Online** pill, its
  agents collapsed under their count (each row shows its avatar, name and state), a meter of the memory Agora uses there
  (its share of the total over all machines, with the amount and the open terminals), and **Start an agent here**, **New terminal** (with
  a live link) and **Manage**. The machine ID is shown once, beside the name, and only when the name does
  not already say it (two machines may share a host name).
- **A machine offline** has a dashed card, "last seen", a note when agents were running there ("2 agents were running: they keep going and
  report back when it connects", nodes are autonomous). **Forget…** is on its management page. An offline machine also shows "last seen"
  on its row in the agent list and in its tooltip.
- **Add a machine** opens the join steps from the page header for the owner.
- **Manage** opens only the selected machine. **Flow permission** shows what it allows and offers the owner commands to run
  locally, with the policy file path and values below. On the machine running the desktop app, **Change** opens local confirmation.
  Machine settings, maintenance, other permissions, and activity have their own sections.
  **All machines** returns to the list. Right-click on a machine still offers shortcuts.

![One machine](screens/machines-redesign-one-machine-light.png)
![A machine offline](screens/machines-redesign-offline-dark.png)
![A request to join](screens/machines-redesign-join-request-light.png)

**Frame colour** (ADR-0113 amendment): with two machines or more, each machine has a colour of its own, teal, violet, sky or mint.
Every window gives the same machines the same colours, four machines four different ones. An agent's pane carries its machine's
colour as a small mark before the machine's name in its head (t-15766; after the avatar where the card is too small for the name), so it is
hard to type into the wrong machine. A machine card's **Frame colour** row changes it,
to one of the four or, with **Custom colour…**, to any other, and back to the automatic one. It is kept in this browser like the layout and
synced as the person's themes are; a chosen colour stays put. One that would be lost on the theme is drawn a little nearer to the text's colour. A colour nobody chose can change when a machine is
added or forgotten (the colours stay apart, so a machine sorted before it may take it); choosing one, its current one too, keeps it.
With one machine nothing is shown.

![A machine card's frame colour](screens/machine-frame-colour-card-dark.png)
![A machine card's frame colour, light](screens/machine-frame-colour-card-light.png)
![An agent's pane bar in its machine's colour](screens/machine-frame-colour-pane-dark.png)
![An agent's pane bar in its machine's colour, light](screens/machine-frame-colour-pane-light.png)

**Rename…** (ADR-0073 Amendment A, t-6196): for the owner of the whole Agora, the **Machine settings** section on the machine's management page
offers **Rename…**: one field with the current name (empty shows the host name, its placeholder), **Save**, **Use the host name**
for a named machine, and **Cancel**. A name has at most 64 characters, and the hub refuses control or hidden characters. The machine's
id never changes, so its agents, roles, history and permissions stay with it. A named machine shows its name, then its host name and
its id: on its card the name stands alone on the title line and the host name and id lead the facts line ("Linux · Laptop · laptop ·
heard 4 seconds ago", the id once when it is the host name), with all three in the name's tooltip; its agents carry the name. `agora hub machines rename ID "Name"`
does the same from the hub's machine.

![A named machine's card](screens/machine-renamed-card-dark.png)
![A named machine's card, light](screens/machine-renamed-card-light.png)
![Rename a machine](screens/machine-rename-dialog-dark.png)
![Rename a machine, light](screens/machine-rename-dialog-light.png)

**Pause all agents…** (ADR-0210): beside Restart, on an online machine that offers `agents.pause.v1`, and in the machine's **More** menu, for the owner. A
machine too old for it says in Maintenance that it must be updated first. The dialog lists who pauses and what is lost (a plain
terminal closes, a background job ends, a prompt waits), the words the agents get, which the person can change, the time to finish (5 minutes) and whether they go on by themselves after a restart. That choice is off with a
reason where the machine refuses it; on Windows it says that it works after Restart and not after Shut down. **Do this after every pause
on this machine** saves the choice on the machine and is not in a project's dialog. When your Agora runs on that machine, the dialog says that
the window is gone during the restart. An open pause is a card on the machine's Overview and Updates tabs: each agent as **Wrapping up**,
**Ready** or **Needs you**, the minutes left, **Stop now** and **Cancel the pause**; when the time is over **Wait 5 more minutes** and **Stop them
anyway**. A stop is asked once more. Once all are stopped it says "You can restart this machine now." and offers **Resume all**; an agent that did not
come back keeps its reason. "You can restart" is never said while one still runs, for one project's pause, or when the window does not know a
machine's word. A project's Overview has the same for its agents, with a button for each machine where they run. Pause and Resume all are signed by this device.
A member sees a pause of a whole machine without its buttons and may pause a project. The window does not know whether its own device is
limited to projects: there the machine refuses, in words. The minutes left are counted from the machine's clock to this window's, so they are
wrong by what the two differ, at least 1 and at most 120.
Lists say **Paused** for an agent a pause stopped, never Finished or an error. The card names the person who asked for the pause, where the hub says it: to the owner, never to a person limited to projects, and not for a
pause asked for on the machine itself.

![A pause while the agents finish](screens/agents-pause-waiting-wide-dark.png)
![A pause whose time is over, on a phone, light](screens/agents-pause-asking-phone-light.png)
![The agents are paused, light](screens/agents-pause-paused-wide-light.png)
![The dialog](screens/agents-pause-dialog-wide-dark.png)

**Restart Agora on this machine** (ADR-0019 Amendment D, t-6297): for the owner of the whole Agora, an online machine's **Maintenance** section offers
it where the machine takes a restart from the window (it runs under a service that restarts it, and its policy keeps `node.restart`
on). The confirm says what happens to its agents: on Linux and macOS they keep running and Agora takes them up again, except those
confined to their folder, which stop and come back as the machine's Resume setting says (F2662, t-6589). On a machine that offers
`node.holder.confined.v1` (ADR-0160 Amendment A decision 7, t-6584 step 8: its `sandbox.hold` is on, the default, on Linux with a live
holder session of link version 7; a machine whose holder is gone, or that has had none yet, does not) those
keep running too, and the confirm counts every agent as kept: per machine, so an
agent its holder could not take still stops. A macOS machine offers `node.holder.confined_terminals.v1` instead (ADR-0160 Amendment B,
t-10836) once its holder has kept a confined terminal agent: the confirm then counts as stopping only the confined agents with no
terminal (adapters), and the terminal ones as kept. On Windows they all stop and come back
that way. **Cancel** is the focused answer; **Restart** signs the decision with this device,
and the machine checks it itself. The dialog then follows the machine: "Restarting…" until its link is back as a new one, then
"Restarted"; after 2 minutes, "not back yet" with where to look on that machine. A refusal is said in words (a restart within 2 minutes
of its start says how long to wait). The same version runs again; nothing is downloaded. On the hub's own machine (`t-6340`), when the
hub offers `hub.restart.plain.v1` in its Welcome, the dialog notes that both the hub and that machine's Agora restart together while
agents keep running, sends `HubRestartPlain`, and follows the hub link back. The window's link comes back with the new hub before that machine's
Agora has connected to it, so the dialog says it waits for the machine ("Waiting for <machine> to connect again…") and says "Restarted"
only once the hub lists the machine again; after a minute without it, it says calmly that the machine has not connected yet and that
its agents keep running (`t-10673`). While an agent's machine is not connected, that agent's prompt box (pane, page and phone)
says it waits for the machine, keeps what is typed, and sends nothing until the machine is back. Its head and session row say "Machine away"
(the head adds when it was last seen) instead of the last state the agent reported, the box leaves out its "Nothing said yet" invitation
above that line, and a terminal agent's Conversation says its lines are "Shown when <machine> is back" and reads them then (`t-10753`). Its Terminal
tab says the same until the screen arrives once the machine is back; a terminal that already shows a screen keeps it (`t-10820`).
The agents lists, cards, tiles, a machine's agents and Give task say "Machine away" of it too, without an age or what it was doing, and
a group's count leaves it out of those that work (`t-13424`).
The terminal client does the same (`t-10876`): it asks an away machine nothing, its chat tab's hint says the line waits for the
machine and Enter keeps the line, a conversation not read yet and a terminal tab with no screen yet say "Shown when <machine> is back",
lines and a screen already shown stay, and both are read again by themselves once the machine is back.
In its list, details, split view and plain list it says "Machine away" for such an agent, with the unknown mark, and never lists or
counts it as waiting for you; the machine's row above it says when it was last seen (`t-10874`).

![The restart confirm (dark)](screens/machine-restart-dialog-dark.png)
![The restart confirm (light)](screens/machine-restart-dialog-light.png)
![The restart confirm on a machine that keeps its confined agents (dark)](screens/machine-restart-dialog-confined-kept-dark.png)
![The restart confirm on a machine that keeps its confined agents (light)](screens/machine-restart-dialog-confined-kept-light.png)

**Project colour** (ADR-0113 amendment, t-571): with two projects or more, each project has a colour too, from the same four, on its
**folder icon** wherever the project is named: the Agents list's folder rows, its Project headings and an agent's header. The line on
the pane bar stays the machine's, so each mark means one thing. In the project-first view, an agent’s head card is softly tinted in its project's
colour ([shell-chrome.md](shell-chrome.md)). A project is one colour on every machine and in every worktree. Its
colour is changed in one place, the palette menu on its heading when the list is grouped by **Project**, and kept in this browser;
a folder outside any project has none. A known limit: the agent avatars use the same four colours, and a machine and a project can
share one; the shape (line, folder, avatar) says which is which.

![The Agents list with each folder in its project's colour](screens/project-colour-tree-dark.png)
![The Agents list with each folder in its project's colour, light](screens/project-colour-tree-light.png)
![A Project heading's colour menu](screens/project-colour-menu-dark.png)
![A Project heading's colour menu, light](screens/project-colour-menu-light.png)

**Old machines** (ADR-0073): a machine not seen for more than a day is listed apart, folded, under **n old machines**, and is not
offered for new agents. An offline machine has **Forget…**, and the old ones have **Clean up…**: one dialog lists them, ticked,
with when each was last seen and how many agents were running then, and one box also refuses them if they connect again (a new join
code is needed then). The dialog is a destructive one (ADR-0102): a red icon chip, the machine as a row, the refuse choice as a
bordered row with its box, then **Keep** (first, and focused) and **Forget ⟨name⟩** (or **Forget n**) in red. A long list of machines
scrolls inside the dialog so the choices below it remain in reach. Your Agora forgets them
for every window (`node.forget`, owner only); what they did stays in the history and the costs, and a machine that connects again comes
back with the agents it still runs. A refusal is shown on the machine's row in red. `agora hub machines` does the same from the hub's
machine.

![Forgetting a machine](screens/machines-redesign-forget-light.png)

**Clean up workspaces** (ADR-0064 decision 3): under **Maintenance** on the machine's management page, for the owner, when the machine is online and answers
it (`workspaces.v1`). The dialog asks the machine, signed by this device, for the folders it made for agents that ended. **Can go**
lists those where nothing would be lost, ticked, each with its folder name, branch and size; **Stay** lists the rest with why (an
agent works there, uncommitted changes or files Git may skip, checked-out submodules or stored submodule data,
commits that may be missing from other local and remote-tracking branches, ignored files that would be lost, ...). It is a
destructive dialog (ADR-0102): **Keep them** first and focused, **Clean build output · frees n** for the build output of those that
stay and are not in use, and **Remove n workspaces · frees n** in red, which sends exactly the paths ticked, signed. The machine
removes nothing that holds work and nothing in use, whatever it is sent; the dialog then says how much was freed and lists what
stayed. A closed agent whose folder is a worktree Agora made (its `agent/` branch) on such a machine has **Remove workspace…**, which
opens the same dialog for that workspace alone (or says the machine did not make it). `agora workspaces clean` does the same on the
machine itself.

On a machine that also takes them (`workspaces.selected.v1`, ADR-0064 Amendment B), the dialog lists **Folders agents work in**: the
folders a person chose for this machine's agents that the window knows (each by its Git top, at most 8), each asked about alone with a
signed dry run, so a folder the machine no longer knows is left out rather than failing the rest. A folder shows the build output that
would go ("target, node_modules would go") and its size, unticked: it is only ever offered. One an agent works in says so and cannot be
ticked. The ticked folders' build output goes with **Clean build output**, together with the workspaces'; a folder itself and the
person's files never go, and the red removal never names a folder. A closed agent's **Remove workspace…** asks about no folder.

**Update to X** (ADR-0019 Amendment A, t-645): under **Maintenance** on the machine's management page, for the owner, when the machine is online, takes updates
from the hub (`node.update.v1`) and names its release target and update channel, and the hub keeps a release of that channel newer
than what the machine runs and not newer than the hub itself. The dialog says what will happen before anything is sent: the version
now and the new one, the channel, how many agents keep running (and how many confined to their folder stop, as for a restart, none on a machine that offers
`node.holder.confined.v1`, and only the adapters on one that offers `node.holder.confined_terminals.v1`), and that the machine restarts its node (and goes back to the version it
runs if the new one does not start). While agents of the machine run in a keeper from an earlier version (`node.keeper.older.v1`, t-15499)
the dialog, the machine's card and its Overview also say that they keep running, that Agora may know their state only from their screens
after a restart, and that the older part ends by itself with its last agent. **Cancel** is first and focused; **Update to X** signs this device's decision over exactly that
release and sends it. The dialog names the machine by its id too when that differs from its name, and, since the window does not know
which machine runs the hub, always says that on the hub's machine the hub shares the program and starts with the new version next time
(decision 9). What is shown is frozen when the dialog opens, so it stays through the machine's restart (it says when the machine is out
of reach before that) and closes only when the person closes it. Until it is sent, **Update to X** stays off with a short note when the live machine no longer fits the offer (offline, no longer
taking updates, or already on that version or a newer one). It then follows the machine's own word after this send only (an earlier
attempt's word is not shown: downloading, checking, restarting) until it runs the new version, or says why it did not: a refusal in
plain words, a put-back, a release the hub no longer keeps, or, when the hub runs an older version, "Your Agora runs X, older than Y: update it first". A release a
node would refuse for its size (a manifest over 64 KiB, a program over 200 MiB) is never offered. Screens:
`screens/machine-update-{dark,light}.png`, `screens/machine-update-sent-{dark,light}.png`.

If a Linux machine reports a restart for this update and stays online on an older version for another 90 seconds,
the single-machine and fleet dialogs suggest running `agora status` on that machine to check whether an administrator
needs to finish the update. The window measures the wait locally. Going offline ends the hint. The hint never retries
an update or advances the fleet.

**A Mac that does not come back** (t-601): a new Agora program on a Mac may need macOS's Local Network permission again, and until it
has it the machine cannot reach a hub on the local network, so it says nothing. The window only infers it: a Mac that is out of reach,
whose last word was *restarting* into a version it has not come back with, for longer than the supervisor's start wait plus 30 s
(90 s). Its card, and the update dialog when it is open, then say "macOS may be keeping it off the local network" and where to allow
"agora" (System Settings › Privacy & Security › Local Network), then to restart Agora on that Mac. It goes as soon as the machine is
back, and does not come again when the machine leaves later, whatever version it came back with. A window opened after the restart knows no stage (the hub's snapshot carries none), so it shows the plain offline card
([ADR-0019 Amendment F](../adr/0019-updates-and-version-skew.md) proposes to change that). Screens:
`screens/machine-local-network-{dark,light}.png` (the demo machines page with `?demo-update&demo-lan`).

**Updates itself** (t-645 step 4): a machine whose settings say `update.auto` shows one short line on its card under its gauges:
"Updates itself (Stable)", or, set but doing nothing, why ("that is not the channel it follows", "it does not run as a service that
restarts into an update", "its settings file could not be read"), and how its latest update by itself goes ("Updating itself to X…",
"Updated itself to X", a put-back, a refusal). Nothing when it is not set and it never updated itself. A machine that updates itself does so on its own schedule, not in the
whole-fleet order: the hub's own machine may update itself before the others (the hub keeps running). Screens:
`screens/machines-self-update-{dark,light}.png`.

**Agents' own updates** (ADR-0166 item 6, t-5518). A machine's page (`#/machines/<id>`: its **Manage** button in the Machines place,
the palette, the link in Settings → Agents), when that machine is online and runs agents' own updaters (it offers
`agent.self_update.v1` under its policy `agents.self_update`), shows, for the owner while the link is live, **Update agents on this
machine** under the cards, headed with the machine's name: it asks the machine what it has when the view opens
(never in the background) and lists each agent it has, not the public list's untested ones, with **Check for update** and **Update**.
The machine page shows the installed version the node reports. A recorded update shows its time and the previous and new versions.
The node keeps that result across restarts (ADR-0181, t-6651). The machine list and the combined plans show whether a check is
supported and whether one completed for the reported version on that machine. A successful check alone cannot establish that no update exists.
Agents that run one program are one row (t-6441): WrongStack's and Antigravity's terminal and chat versions, which one update replaces
together, updated through the terminal version, whose program the machine's updater names. A machine that says which of its kinds
update themselves (ADR-0166 Amendment A, `AgentKind.self_update` and `update_check`) decides instead: a row shows only for a program
one of whose kinds it would update, through that kind, and **Check for update** only where that kind has a check (not for Claude Code
or Codex, which update without one). An older machine that says nothing keeps both buttons on every row.
Either opens the machine's own plan (the agent, the program it found, the words it runs, the version now) with **Not now** focused;
where agents of that kind are running it says how many, and **Update even while they run** asks the machine for a new plan that names
that choice. The window signs only a plan whose hash it computed itself, then shows the updater's own lines as they come and how it
ended (the new version, or why not). **Update all** on that list, and **Update all agents** beside **Add a machine** when two or
more online machines run agents' own updaters (pressed, it asks each what it has; one that does not answer is left out), first ask
every machine for every agent's plan, one agent at a time per machine and the machines at once, and show them in one dialog: agents
whose plans run the same program with the same words are one row, a refusal says why in its own words (npm's in one line, its
commands under **How to fix**), and a row with any agent running is left out unless **Also update agents that are running** is ticked
(which asks for new plans naming that choice). Nothing runs before **Update N agents**; then every agent of a row is planned again just
before it runs, and the row runs only when each plan still runs what was shown (signed then). A machine runs one at a time and starts
the next once it says how the last ended; the machines go at once, one failing never stops another, and each row says how its run
ended. Closing the dialog starts nothing more. Screens (the demo with `?demo-agent-updates`):
`screens/machine-agent-updates-{dark,light}.png`, `screens/machine-agent-update-npm-{dark,light}.png` (npm's refusal),
`screens/machine-agent-update-all{,-done}-{dark,light}.png` (the dialog), `screens/phone-machine-agent-updates-{dark,light}.png`.

**Update machines…** (ADR-0019 Amendment A decision 8, t-645 step 3): beside **Add a machine**, for the owner, when two machines or more
have an offer. The dialog lists them as they were when it opened (name and id, version now and new, the agents that keep running), the
hub's version, and each one chosen (a box per machine; one that no longer fits cannot be chosen); **Cancel** is first and focused. Then
one machine at a time: its decision is signed when its turn comes (one decision names one machine), and the next is asked only after the
machine is back, online, on the new version with no refusal or put-back said for this send (a done word is not needed: an older
program never says it, and a window that connected again has lost what the machine said); a dot and a line per machine say where each
stands. A machine counted done that says later that its update was put back (its new program did not stay up), or runs an older
version again, fails there: no machine after it is asked, while the one in hand finishes on its machine. A machine already
on the version by then is skipped; one that no longer fits when its turn comes (offline, no longer taking updates), a refusal, or a
put-back stops the rest, which read "Not asked", and the dialog says which machine and why. **Stop after this machine** never stops a
machine in the middle; the dialog closes only once nothing is being updated. The hub's own machine goes last and says what that does to
the hub; the hub marks that machine in the owner's window (ADR-0019 Amendment A, `hub_local`), and only its single-machine dialog then
says it; without the mark, both dialogs say it for any of them. Screens: `screens/fleet-update-{dark,light}.png`,
`screens/fleet-update-running-{dark,light}.png`.

![Remove workspace on a closed agent](screens/closed-remove-workspace-dark.png)
![Remove workspace on a closed agent, light](screens/closed-remove-workspace-light.png)

![Cleaning up a machine's workspaces](screens/machines-workspace-cleanup-dark.png)
![Cleaning up a machine's workspaces, light](screens/machines-workspace-cleanup-light.png)
![My machines on a phone](screens/machines-redesign-list-phone-dark.png)

### Letting a machine take over

ADR-0086 Amendment B (t-947). In the owner's window (the owner of the whole Agora, with this browser's key), the machine's **Permissions** section
has **Let this machine take over…**, or **Stop letting it take over…** once it may; never on the card of the machine this Agora runs
on, and not for a member, a viewer or the demo of a built app. Each opens a confirm in the kit's dialog style: "Let Laptop take over?"
says what it means (the machine may keep an up-to-date copy of this Agora, its people, machines and activity, never its keys, so it can
take over if the machine this Agora runs on is lost; this browser signs it; it can be stopped at any time), or "Stop letting Laptop take
over?" (it deletes its copy). **Cancel** comes first with the focus; nothing is sent before the second button. Then the hub drafts the
permission, this browser signs it with its device key, and the hub checks and keeps it (docs/specs/protocol.md "The standby grant"); a
refusal says why in words (this browser no longer trusted, changed meanwhile, the machine gone, not the owner) and the dialog stays open.
A card whose machine may take over shows one muted line, "Can take over this Agora if the machine it runs on is lost". The words never
say standby, grant or serial. Screens: `screens/take-over-card-{dark,light}.png` and `take-over-confirm-{dark,light}.png` (`scripts/screenshots-standby.mjs`).

One step left as administrator (ADR-0151 Amendment A, t-6046), in the owner's full window only: on a Linux machine whose local service
runs the root-owned copy of Agora, an update leaves one install to run as administrator. The machine's card then says "One step left on
<machine>: run this as administrator", with the exact command on one line that scrolls inside its copy box (never wrapped mid-word) and "Then restart the local service on that machine, and it
runs Agora <version>." under it (in the accent tone: a fact to act on, never amber); Machines lists each such machine under its update line, with **Show**. The
window runs nothing, and shows the command only when it is exactly that one install over `/usr/libexec/agora-step/agora`. It goes when
the machine says it runs that version. Screens: `screens/root-step-card-{desktop,phone}-{dark,light}.png` and
`root-step-line-{dark,light}.png` (the demo's `?demo-root-step`, `scripts/screenshots-root-step.mjs`).

![One step left on a machine, on its card](screens/root-step-card-desktop-light.png)

Confined agents without a space of their own (ADR-0151, t-10724): on a Linux machine that gives confined agents no user and mount
namespace of their own, they share the machine's terminals and shared memory, and the machine's card says "Confined agents on <machine>
can reach its terminals and shared memory", with why in one line (the system profile names another copy of Agora; Ubuntu's restriction;
user namespaces off; none left; a private mount refused). In the owner's full window, when the machine knows the one command that
gives them back, it follows on one line in its copy box, with "Run it as administrator on that machine, then restart its local
service."; otherwise "Run `agora doctor` on that machine to see what to change." In the accent tone, as the root step. Nothing when
they get their own space, or when the machine does not say (an older one, macOS, Windows). The window runs nothing and shows a command
only when it is one of the two the protocol keeps. Screens: `screens/agent-namespaces-card-{desktop,phone}-{dark,light}.png` (the
demo's `?demo-agent-namespaces`, `scripts/screenshots-agent-namespaces.mjs`).

![A machine's confined agents without a space of their own, on its card](screens/agent-namespaces-card-desktop-light.png)

How the machine's copy follows (ADR-0086 step 4, t-947 4d-4), in the owner's window only, on the same card under that line:
"Standby machine: up to date" (muted), "Standby machine: behind since today, 12:35 PM" or "Standby machine: not connected" (in the ink, with
a warning sign; never amber, which means "needs you"). A machine that keeps no copy shows nothing, and so does any window that is not
the owner's. Below that line, the owner sees which machine to run `agora status` on to check whether it can take over. When the
window has no signed address, it asks the owner to confirm the address first. Only the standby can check its own saved address.
When there is a standby machine and none of them is up to date, the machines page says so under its summary, in the danger
tone: "No standby machine is up to date: if the machine this Agora runs on is lost, recent changes may be lost with it." The words are
"standby machine", never hub, node or replica. Screens: `screens/standby-following-card-{dark,light}.png` and
`standby-warning-{dark,light}.png` (the warning from the demo's `?demo-standby-behind`; the default demo stays without it).

![The owner's warning when no standby machine is up to date](screens/standby-warning-light.png)

![A machine that may take over](screens/take-over-card-dark.png)
![The confirm, light](screens/take-over-confirm-light.png)

### Automatic take-over

ADR-0086 Amendment E (t-3558 S3b). In the owner's window, with this browser's key, and only while the hub says it can do it (it says so
from S4 on), the machines page has an **Automatic take-over** card under the standby warning. It is not shown with fewer than two machines
allowed to take over, and never to a member, a viewer or the demo. Off, it says how many machines here may take over and has
**Set up…**; on, it says until when, what happens ("If the machine this Agora runs on is gone for about two minutes and most machines
agree, the first machine on the list that can reach the others takes over") and the list in order, each "can take over" or "only votes",
with **Turn off…** and **Change…**. When the card is narrow the actions sit below the text and each machine's role can wrap.

**Set up…** and **Change…** open "Take over by themselves?": the machines allowed to take over, each with a box, a role (**Can take
over** or **Only votes**; a Windows machine only votes for now, said under it) and up and down buttons for the order, then **For** 7 or
30 days. **Turn on** needs two machines, one of which can take over. **Turn off…** asks "Turn off automatic take-over?" (machines keep
their permission and their copy). **Cancel** comes first with the focus; nothing is sent before the second button. Then the hub drafts
the next record, this browser signs it and its take-over part with the record's device key, and the hub checks and publishes it; a
refusal says why in words (a machine that has not connected its copy since this Agora started, a Windows machine set to take over, the
list changed meanwhile) and the dialog stays open. After one take-over it is off until the owner sets it up again.

The "Confirm your Agora's address" card says, when the next record keeps a list in force, that its machines can
still take over until its end and that confirming signs that too. The words never say lease, vote, candidate, grant or record hash.
Screens: `screens/auto-takeover-strip-{dark,light}.png`, `auto-takeover-set-{dark,light}.png`, `auto-takeover-off-{dark,light}.png`
(`scripts/screenshots-auto-takeover.mjs`, from the gallery).

![Automatic take-over off and on](screens/auto-takeover-strip-light.png)
![Choosing the machines](screens/auto-takeover-set-dark.png)

## When an agent’s name remains but its machine has lost the record

A saved name can outlive the information the machine needs to resume or restart the agent. If the machine no longer has
that record, use **Start an agent** to start a new one. The window explains this possibility when the machine cannot
offer the saved run for **Resume** or prepare **Start again**. Other conditions can cause the same refusal, so the
window keeps the actions available.

## Earlier saved session

After **Start again**, an agent's conversation can offer **Earlier saved session** on its latest fresh-start notice when
its machine can serve the archive. It opens a read-only conversation with **Load earlier messages**. Closing it returns to
the live conversation and its draft. The machine retains one saved predecessor, which can predate an unsaved run.
The terminal client's command palette offers the same action for the active conversation. Scroll up to load more,
up to 1,000 loaded entries, and press Esc to return to the same draft and reading position.

![Earlier saved session action in the light theme](screens/chat-earlier-notice-light.png)
![Earlier saved session action in the dark theme](screens/chat-earlier-notice-dark.png)
![Read-only earlier saved session in the light theme](screens/chat-earlier-session-light.png)
![Read-only earlier saved session in the dark theme](screens/chat-earlier-session-dark.png)

## Layout (editor-style, 2026-11-12)

The window is laid out like an editor, with the terminal as the content. At most two side panels are visible (visual-language.md); each hides with its button.

- **Title bar:** product mark, the search and command field (Ctrl+K, or the key chosen in Settings > Keyboard, `keybindings.md`), connection state, device. The language is chosen in Settings (Appearance) and in the command palette, not in the title bar.
- **Left, Projects** (the list opens grouped by project; [`sidebar-projects.md`](sidebar-projects.md), t-2306): **Needs you** on top,
  then **Pinned** projects by name, then **Recent** ones: those with a running agent first, then those whose agents all stopped or
  that have none, each part the project whose newest agent started last (or that was added last) first; an agent's start or end moves
  a row, a state change never does. The rows are the person's own list (ADR-0157: kept in this browser until the hub keeps it) and every
  project an agent runs in. A project with no agent stays and says **No agents yet**. A project heading's ⋯ menu has **Pin to the
  top** or **Unpin**, **Colour** and **Remove from list**. Removing never deletes files, stops an agent or changes a board: with no agent
  running it goes at once with a short **Removed … · Undo** line, with agents running it asks first (**Keep it** in focus) and its
  agents are listed under **Other agents** until they end. **Add a project** (the header's folder button, and the list's foot on a wide
  window) chooses a machine and a folder (a known one, a typed path or Browse folders), shows the machine's answer before anything is
  added, can pin it, and only writes the list: nothing on the machine changes and no agent starts. A viewer gets no Add. Agents whose
  machine gave no project id are grouped by machine and folder and cannot be pinned or removed. Search finds projects by name, and
  agents by name, machine or branch. Screens: `docs/ux/screens/sidebar-{list,add,remove}-{dark,light}.png`,
  `sidebar-list-{dark,light}-narrow.png` (`scripts/screenshots-sidebar-projects.mjs`). In the window shell, Board's and Home's project
  lists and the project picker follow the same list, with the same ⋯, pinned first; Board keeps removed projects in a folded
  **Removed** group with **Put back** (t-5494, [`sidebar-projects.md`](sidebar-projects.md)).
- **Left, by machine** (Group by Machine): a tree of machine, folder, agent. A machine row has a status dot, its name, its agent count and a start button (visible on hover and focus); an offline machine says **offline · 2 hr** (how long it has been away; its tooltip says when it was last seen). An agent row leads with the agent's avatar (its colour and the first letter of its kind, with an amber dot when it needs you), then the name, and trails its facts: the shared-folder label, the changed files as a neutral **±6** (its accessible name says "6 files changed"), the acts-without-asking bolt bare in red, and the state's shape last. The agent in front is an accent tint and a bolder name, never a bar on its edge (ADR-0102). Agents a machine's restart stopped are under **Stopped** (its tooltip and accessible name say "Stopped when the machine shut down"), each with a neutral mark that says "Stopped with its machine", never Finished, and so do its pane, its tab, its pane bar and its Home tile; **Closed** agents wait under their own heading with a quiet **Clear**. The project filter and search narrow the tree. Clicking an agent opens it as a tab; clicking the one in front closes it. On a narrow window (700 to 1023 px) the list starts hidden and, when shown, sits above the panes with a height of its own (up to about a third of the window, never less than its search, project filter, Group by and a few rows); its agents scroll inside it, the panes take the rest, and the panes' tab bar always starts below it (#1069; `scripts/e2e-midwidth.mjs`, screens `docs/ux/screens/midwidth-900-{light,dark}.png`). Screens: `docs/ux/screens/explorer-redesign-desktop-{dark,light}.png`.
- **Stopped with its machine** (ADR-0205). When the machine explains why it did not bring an agent back, the agent's row,
  summary and full page show the reason in muted text. The phone shows it under the row as well. A refusal updates that same
  interruption. The reason goes away at the next start. A machine that gives no reason keeps the existing wording and actions.
  An agent whose process outlived its machine's Agora says **Still running** instead, in the unknown shape, with no time it ended; **Stop it**
  stays beside it.
- **Middle, panes (ADR-0068, [layout.md](layout.md)):** a layout of panes and tab groups: the Fleet tab and one tab per watched agent by default, or 1x2, 2x1, 2x2, 3x2 and one large with three small from the **Layout** menu in the title bar, saved by name, exported and imported. Panes are split, resized by their dividers, dragged onto each other, maximized and restored; a pane can follow what needs you or the selected agent. Above each terminal: the pane's head card names the agent, "machine · folder" and its state (t-4420), then one info line (t-4239): the branch, the chips, and changed files (a neutral chip) once; History, Open beside (Changes, Files, File manager), Full size and **Copy agent address** are in the pane's ⋯. The agent's chips (the model, shared items, Acts freely, Asks less, confined, unread, Can't receive mail, the account) take the room the row leaves: those that do not fit leave it, least needed first (the account, shared items, the model, then the rest; the unread count, Can't receive mail and Acts freely last), into one **+N** chip whose menu names each of them and runs the unread chip's Team chat, so a chip never runs over the state (t-2935). Screens: `docs/ux/screens/pane-header-chips-{1280,1024,700,menu}-{dark,light}.png` (`scripts/screenshots-pane-header-chips.mjs`). A tab names its agent with the avatar and the name; a pane's bar does the same, and a lone agent pane has no bar: its head card is where it is dragged from, with ⋯ and Close pane (t-4420).
- **Work a shared folder keeps too long (ADR-0173, t-5974 step 3):** beside a shared folder's changed-files count, in the pane's header
  and in the rail's Changes list (there on a line of its own under the row's name, so a narrow rail keeps the name and count, t-6579),
  a neutral tag says what that folder has kept past its machine's limit (`workspace.held_after`, 2 hours
  by default): **3 files uncommitted for 3 hr** (changed while no agent holds the file, for that long) and **1 commit not pushed**.
  Its tooltip says what is counted. It comes from the folder's machine (`WorkspaceHeldChanged`; a window that opens later reads the hub's last one from its snapshot,
  `Snapshot.workspace_held`, ADR-0176) and goes when the machine says the folder keeps nothing. No new
  screen. Screens: `docs/ux/screens/held-too-long-pane-{dark,light}.png` (`scripts/screenshots-held-too-long.mjs`, `?demo-held`).
- **Tool panes (ADR-0068):** Terminal, Changes, Files and File manager are panes of the layout, not only dialogs and side panels: they are placed in splits and tab groups, dragged, maximized, closed and remembered on this device with the rest of the layout. Open one from the **+** of a tab group (also **New terminal**), from the command palette (**Open Changes beside**, **Open Files beside**, **Open the File manager beside**, **Open the terminal beside**, **Start a new terminal**), from the pane's views (Files, Changes; t-3977) and its **Split right** or **Split down**, from the changed-files chip there, and from the icon beside each workspace in the rail's Changes list. Opened from an agent, a pane shows that agent's folder; opened from nowhere it shows a short list of the folders (or terminals) it could show. A pane's bar names the folder and switches to another (another agent's, the same project on another machine) without closing the pane; the pane's own name leads in its tab (**Changes · claude · amber**). A tool already open for that agent comes to the front instead of a second one; a terminal for an agent already on screen brings that agent forward. Phones keep their single column and the dialogs.
  - **Changes:** the files list (grouped by folder, filter by status and name) beside the diff, as in the review screen: side by side or unified, unchanged lines folded and shown on request, the file as it is now. Not available without a link to the machine (it says so).
  - **Files:** the tree, a file with syntax colours and the places it changed in the gutter, open files as tabs, search by name (`/`) and in the file (Ctrl F).
  - **File manager:** a breadcrumb, a folder tree (one Tab stop; arrows, Right and Left), and a list of name, kind (an icon and a word, by extension) and size that sorts on a click on the column and filters by name (`/`). Arrows move between rows, Enter or a click opens a folder or previews a file (syntax colours; text only, a private file is never read), Backspace or Left goes up, Escape closes the preview, then clears the filter. While the agent works, the folders in sight and the open preview are read again on the same signs as in Files; the selection, the sorting and the scroll place stay. **Copy path** (relative to the folder), **Download** (a chosen, non-private file, as the machine returns it), **Agent terminal** (the agent's terminal beside, at the folder's top only). **Rename, Move, Delete and Upload are shown switched off** with the reason as their tooltip and description: changing files needs your approval on the machine and a policy the machine does not offer this window yet. Not shown, because the machine does not report them: a modified time, a full path, listing a folder outside an agent's own. The chosen folder and file are an accent tint; the row with keyboard focus has a ring on all four sides (no bar on one edge). Screens: `docs/ux/screens/explorer-redesign-files-{dark,light}.png`.
  - **Terminal:** one agent's terminal as a tile. A plain terminal on a machine and folder is a normal start of the `shell` kind (**New terminal** opens the start window on it, then the new terminal appears as a pane); a machine without a `shell` manifest says so and offers the agents instead.
  - Every pane has an empty state (nothing to show yet, with what makes it appear), a loading state, and an error with Try again; all are announced, keyboard-operable and still under reduced motion.
- **Right, Details:** an icon rail that is always visible (also on a narrow window), with Needs you (badge with the count; opens first whenever something needs you), Changes (count), Board, Messages, Clipboard and Usage (Board appears only when there is something, Usage once anything is measured or any machine is known; Usage is a bars icon, and shows tokens, context and time, never money, with the open subject's own tooltip left off so it cannot cover the panel's values). Each icon has a tooltip with its name and shortcut (Alt+Shift+1 to 6 by place, unless changed in Settings > Keyboard; the same key closes the panel). The subject opens beside the rail and is part of the layout on a wide window; from 700 px up to the wide layout (a desktop window at 120 % zoom or more is about 1000 CSS px) it takes its own room and pushes the agent list and the panes aside, so it never covers a terminal or its input line (t-1149); below 700 px it is a drawer over the content (Esc closes it); whether it is open and which subject is remembered on this device. The Needs you icon is always there, on Home too: it is never hidden, even though the Fleet console lists the same requests. The Needs you list shows each agent once: by its request's card when it has one (the card opens the agent), else by a row (an agent that waits in its terminal with no request open) (`docs/ux/screens/approval-panel-*.png`).
- **Right, Clipboard** (t-6188): the copies made in this window, newest first. A copy is anything copied with the terminal's copy key, a
  Copy chip, a Copy menu item or the right-click Copy, and also a terminal program's clipboard offer (OSC 52) and an agent's
  Copy last reply once their Copy is pressed, listed under that terminal's or agent's name (t-6197). Each row shows a short preview, where it was copied (the machine and the pane, or
  "This window") and its age. Text that looks like a key, a token or a password is masked until the row's text is hovered or focused.
  The row's button pastes into the terminal or agent draft the person used last, named on it ("Paste into claude · amber"), through that
  pane's own paste: bracketed paste, the multi-line check, and the refusal while typing waits for the owner's OK. The row's ⋯ holds the
  other open terminals and drafts, Copy to this device, and Remove. Nothing is pasted until a click, and the focus then moves to that pane.
  The list lives in memory only, for this window's session: never in storage. Lock, sign-out and turning off "Keep a history of
  copies" (on for each new session) empty it, and Clear empties it at once. On a phone it is a page of More.
  With the shared clipboard (ADR-0164; its amendment of 2026-12-11), a device not in it yet shows the line "Copies made here stay in
  this window…" with **Set up**, which opens the shared clipboard's window; one waiting to be let in shows **Open**, and one with a
  device not checked yet shows **Check devices** (nothing is sent until then). Once in, **Send my copies to my other devices** is on:
  each copy goes, sealed, to the person's other enrolled devices, except one that looks like a secret, which goes only by its ⋯ **Send
  to my other devices**; a copy that went says **Sent**. The other devices' copies are listed under **From your other devices**
  (their source, their age; asked again every 10 seconds while the tab is shown), pasted or copied here the same way, and kept 15
  minutes, each named by the device it came from (sealed with the item, so it stays after a reload). Remove on one of them takes it
  off every device where the hub offers that (ADR-0164 Amendment B, `clipboard.remove.v1`); on an older hub the menu says **Remove
  from this window** and hides it here only (`docs/ux/screens/clipboard-tab-*.png`, `clipboard-setup-*.png`,
  `scripts/screenshots-clipboard.mjs`; across two devices: `scripts/e2e-clipboard-tab.mjs`).
- **Tab rows that do not fit** (the pane tabs): they scroll sideways, the edge with more fades, the tab in front is kept in view, and a **+N ▾** button (its accessible name **More tabs**, its count the tabs that are cut off) lists them, with the one-mark signal for a tab that needs you, failed or works (t-3977). Tabs never shrink to fit: every tab keeps its whole name (up to 160 px) and its every mark inside its frame (t-5159), and the ones that do not fit are out of view behind **+N ▾**, the same in Chromium and WebKit (t-4664, `scripts/e2e-tab-names.mjs`; shrunk to their floors, the names behind the front tab lost their kind beside an empty gap). A tab's close button shows on the tab in front, on hover and with focus inside; Delete closes the tab from the keyboard. Screens: `docs/ux/screens/pane-tabs-{strip,hover,more}-{dark,light}.png` (`scripts/screenshots-pane-tabs.mjs`). When the strip is narrower than the tab in front, that tab keeps its avatar and about eight characters of its name, which gives way from the front so the colour word that tells two agents of one kind apart stays (**clau… · teal**); the kind shows a few letters or leaves whole with its " · " (**teal**, never **c.. · teal**; the avatar still shows its kind, t-3963); the tab in front shows its whole name up to 160 px, or the strip's width, its agent number and finished check giving way before its name is cut (t-5159).
- **A pane's tools** (t-3977, [shell-chrome.md](shell-chrome.md) "Pane strip"): the agent's views are the pane's head card's, under its bar (t-4359): one segmented control of named buttons that switches what the pane shows (the agent itself, as its **Terminal** or its **Conversation**, then **Files** and **Changes** where the window has them; the one shown is pressed), then **Restart** and **Stop**. At the right of its bar, a **Restore** while a pane is maximized, then **⋯**: **History**; **Show**; **Split right**, **Split down**, **Maximize**, **Move to**, **Swap with**, **Take out of the tabs**; **Copy agent name**, **Mute this agent's sounds**; **Reopen closed tab** (`Ctrl Shift T`) and **Close pane** (`Ctrl W`), each with its key from the key registry. The agent's own row no longer carries History, Files or Open beside.
- **The focused agent's figures** (t-15766): in the Agents place, the right sidebar's Needs you tab shows them under what waits, so they never
  move an answer: how full its context is (a ring and "Context: 84 k of 200 k"), tokens used, processor and memory. Each is there only while
  the agent or its machine reports it, never a zero in its place, and with nothing reported there is no block. No cost, by Usage's rule.
- **An agent pane's info row** (drawn only when it has a fact to say, and the agent's plan limits are a button in the head, after its views, t-15766; t-3977, [shell-chrome.md](shell-chrome.md) "Pane strip"): under the head card's names, one 24 px muted line cut from its end: the branch and the agent's chips, then its changed files (the machine, the folder and the state are the head card's, t-4420); each part is a cell of the row's full height with a hairline to the next (`docs/ux/screens/pane-info-row-{dark,light}.png`). The agent's state is its tab's dot (the state's word in the tab's tooltip) and the head card's pill, who may type into it is never in ⋯ and never in the bar or the head (t-4403, the maintainer): a grant for this agent alone is a slim line at the pane's bottom, under the terminal where the person types, with its time left, Extend in its last minutes and End; a grant for its whole project or machine shows once in the window's status bar, not in every pane it covers (the full-size view, which has no status bar, shows its agent's grant of any reach at its bottom; screens `docs/ux/screens/typing-grant-{pane,status}-{dark,light}.png`), and the terminal's text size, row height, lines of history kept and its three switches are in the pane's **⋯** under a **Terminal** heading, shown only while the pane shows a live terminal. **Close agent…** is ⋯'s last row, in the danger colour. Screens: `docs/ux/screens/pane-tools-menu-{dark,light}.png`.
- **Narrow panes** are measured by their own width, not the window's: a pane's bar holds the agent's views and ⋯ (t-3977: split, maximize and the rest are always in ⋯), and below about 416 px it folds the views into ⋯'s **Show** too, so the name keeps the room. Where even that is too narrow (a tab row under 176 px, a bar under 208 px: below that fewer than six characters would show) a tab or the bar shows the avatar and the state only, with the name as its tooltip and its accessible name, never a few letters of it. Under about 384 px an agent's header drops the machine and the branch (they stay in its tooltip) so the folder reads whole, and its tools wrap inside the pane. Screens: `docs/ux/screens/explorer-redesign-narrow-{dark,light}.png`.
- **Agent-list cards** are framed cards of two lines (the maintainer, 2026-12-03, replacing "always one line" of 2026-11-27), so a card says more without wrapping. Line one is who it is: the avatar, the name (line one is the name's own; "started by …" follows it and truncates), then the acts-without-asking bolt, a finished mark and the state's shape, which always show (#945). Line two, in small muted text, is the agent's model and reasoning effort ("opus · high", the kind's name when the model is unknown; the effort is left out first where the line is narrow) and a compact context bar where the line has room (t-5849, t-6626); an agent that needs you says what it asks there instead, in the ink colour (t-4238); a plan-limit chip may follow. Its state is in the avatar's dot, the state's shape, and words for a screen reader. What it is doing (the board task it holds, a chat agent's latest line, its activity), its branch, machine, shared folder and changed files are in the card's title, not on the card. Each line is cut at its end, never wrapped; the card's tooltip starts with the full name and has every fact in words. The card in front is an accent tint with an accent border, never a bar on its edge. In the window shell an agent that needs you is listed once: first in its group, with its ask on line two (Home's Needs you and the status bar say it too). The old frame, which has no Needs you place, keeps a **Needs you** section above the groups that repeats them, most urgent first, in every grouping but by state (which already puts them first). Each group is a card whose head is a title band on a darker surface, its rows below it with no guide line (t-5122, [sidebar-projects.md](sidebar-projects.md)). A group's head (a machine, a project, a kind) counts the agents that need you and that work, each with its state's shape, then all of its live agents (and the project's `×N` when it is open on several machines), so a folded group still says it. Its name keeps 12 characters (its own length when shorter): where the counts do not fit beside it, they fold into one count, what needs you with its shape, else how many agents, and their words are the head's tooltip and a screen reader's. An offline machine's time ("offline · 2 hr") shows whole or, where the name and the folded count leave no room for it, not at all; the tooltip has it. The head's + and ⋯ take no room while hidden; they lie over its end on hover or focus, as a card's Rename and ⋯ do. Screens: `docs/ux/screens/agents-list-fit-{220,288}-{dark,light}.png` (`scripts/e2e-agents-list-fit.mjs`, the window shell's list, t-4238); `docs/ux/screens/agents-list-{machine,project}-{dark,light}.png` (`scripts/screenshots-agents-list.mjs`, a real hub and node with the fake adapter, under the shell, retaken 2026-12-08 after t-4238): grouped by machine and by project, an agent that asks first in its group with its ask on line two, no Needs you section.
- **Agent numbers** (t-2346; the maintainer's explicit exception, 2026-12-05, to "no internal terms in the UI"): agents, reports and
  the lead name an agent by its id (`agent-123`), so its number is shown as a small muted **#123** right after its name: on its card in
  the list (Needs you included), on its Home tile and request card, in its tab and in its pane bar. Numbers repeat across machines, so
  where two agents shown together share one, each says its machine too (**mac #40**). The tooltip and the accessible name give the full
  id (**mac/agent-40**). The name gives way before the number does. The list's search finds **#123**, **123** and **agent-123**. An
  agent whose machine gives it no such id shows no number. Screens: `docs/ux/screens/agent-numbers-{dark,light}{,-narrow}.png`
  (`scripts/screenshots-agent-numbers.mjs`).
- **Group by** (the agent list and the Fleet console share one choice, remembered on this device): Project (the default), Machine, Agent (kind) and State. A project is the hub's machine-independent project id, so the same project open on several machines is one group, marked **Same project · n machines** (on tiles, in the list and on the group), with a gentle hint when agents on two or more machines have changes in it (in the agent list a neutral mark in the group's head, its
words in the head's tooltip; under the Fleet console's group a line). Folders that merely share a name are never merged; an agent without a project id is grouped only with the same folder on the same machine.
- **Agent header** (t-16001). The state ring, name and view buttons stay together. The context ring opens usage. Warnings wrap
  below them, and ⋯ opens **About this agent**. A chat's Model, Mode and Effort controls stay with the composer when offered (ADR-0090).
- **Acts-without-asking sign:** an agent that acts without asking (started with a permission-skipping option, or switched to a mode or setting that skips approvals) shows one sign and no words, everywhere it is shown: a lightning bolt in the risk colour (the fixed red of `--diff-removed`), never the amber warning sign of the limit chip, which keeps its percentage. Its accessible name and its tooltip say what it means ("Runs without asking: Started so that it acts without asking you first"; after a switch, that it holds until the agent ends or is switched back, "with your approval" only when this window saw the approval, and the mode or setting that causes it, "Because of: Mode: Bypass permissions"). The tooltip opens on hover, on keyboard focus and on a tap, stays open while the pointer rests on it, is drawn over the page so a row or the window's edge never cuts it, and closes on Esc or a tap elsewhere. Where the sign is inside another control (an Agents-list row, a tab, a tile, a give-task row) it is not a stop of its own: that control's keyboard focus opens the tooltip, a tap on the sign shows it without pressing the control (a tap elsewhere on the control still does), and the meaning is part of the control's name (a tile's own label says "Runs without asking"; the Agents-list row's tooltip says it too). Screens: `docs/ux/screens/agents-no-ask-tip-{light,dark}.png`, `session-no-ask-tip-{light,dark}.png` (the tooltip; the chat composer's sign now sits beside Mode as a red-tinted tag: `polish-redesign-chat-acts-freely-{light,dark}.png`).
- **Account chip (ADR-0134 decision 4):** in the owner's window only, an agent started in one of its machine's accounts shows a quiet
  **Account: Work plan** chip in **About this agent**, named by the owner's label (the window asks the machine for its accounts once, signed,
  if it has not seen that one; until then it says **An account of this machine**). Members and viewers never get which account an agent
  uses. Screens: `screens/agent-account-chip-{dark,light}.png`.
- **Asks less chip (ADR-0101):** an agent that holds at least one "always" answer shows a quiet **Asks less** chip (neutral chrome) on its tile, pane header and chat controls; the tooltip and accessible name list what it remembers. It never shows beside Acts freely. See `docs/ux/approvals.md`.
- **A chip's tooltip (t-12188):** a chip whose words are cut short (Runs inside, Account, Model, Shared, Unread, Confined, Asks less,
  Can't receive mail, Wakes on mail) has its whole meaning as its accessible name and as the same tooltip the acts-without-asking sign
  draws (`components/Tip.tsx`): on hover, on keyboard focus and on a tap, drawn over the page and kept inside the window, open while the
  pointer rests on it, closed by Esc, blur, a press elsewhere or a scroll, shown at once with no motion. One tooltip shows at a time,
  a control's own (`components/kit/Tooltip.tsx`) included: hovering one hides the tooltip of the label the keyboard is on, and it comes back
  when the pointer leaves (`components/tipOwner.ts`, t-12311). Esc closes the tooltip first, and the dialog, popover, menu or sheet under it on
  the next press. Esc typed in a terminal, or in a text field outside a dialog, also reaches that terminal or field when the mouse only rests on
  the label. A chip inside another control (a
  tile, a button) takes no focus of its own and keeps the browser's tooltip. Checked by `scripts/e2e-chip-tip.mjs` in Chromium and WebKit
  (screens: `chip-tip-{dark,light,classic,high-contrast}.png` with `AGORA_SCREENSHOTS`).
- **Unread chip (ADR-0147 Amendment A):** an agent that has Team chat messages waiting unread shows a quiet **2 unread** chip (neutral
  chrome, never the needs-you colour: it waits on the agent, not on you) on its tile and in its pane header; its tooltip and accessible
  name say "2 Team chat messages it has not read yet", and the tile's own name says it too. A count only, never who sent them or what
  they say. Hidden at 0 and for an agent that is not running. Live: the window reads the count from the hub's snapshot and the
  machine's changes (`mesh.unread.v1`), only while the agent runs, and shows a time the machine's clock puts in the future as now. In
  the pane header the chip is a button ("… Show them in Team chat"): it opens Team chat in the side panel at the messages written to
  that agent (to it alone, or a channel post that reached it; no task notices), under a line **Messages to <agent>** with **All
  messages**, which shows every row again. Every Team chat in the window (side panel, layout panel, phone) follows that choice until
  then; a reload forgets it. If the window holds none of them it says so. The tile's chip stays inside the tile's one button and opens
  the agent, as the tile does. Screens: `screens/unread-chip-{card,pane,chat}-{dark,light}.png`
  (`scripts/screenshots-unread-chip.mjs`).
- **Can't receive mail** (ADR-0175 decision 6, t-6332 slice C): a neutral chip beside the unread one, on a running agent's card and pane
  header, when its machine says nothing can bring it messages from other agents (no Agora mail tool, no hook and no rule for when it is
  ready), so a person sees why messages to it wait unread. Its tooltip says why ("It has no Agora mail tool, …"); the card's label names
  it (Home's short cards show no chips). Hidden for any other answer, for a word the window does not know, and once the agent stops. Live:
  the hub keeps what the machine last said while the run lasts (`mesh.reach.v1`). The phone's agent screen shows the chip with its reason
  in words beside it (a touch screen has no tooltip), below any request cards (t-6496). Screens: `screens/no-mail-pane-{dark,light}.png`
  (`scripts/screenshots-no-mail.mjs`, demo `?demo-no-mail`).
- **Wakes on mail** (t-6402): a neutral chip on a closed agent's card and pane header when its run ended by itself and its machine keeps
  it for mail (ADR-0167 Amendment B, up to a week), so a message from another agent starts it again. Its tooltip says so; Home's short
  card names it in its label. It goes when the agent starts again, when its machine no longer keeps it (the time passed, or it was
  forgotten, closed or stopped), and when its machine restarts until that machine says it again. On the phone's agent screen it shows
  as "Can't receive mail" does there, with its reason in words (t-6496). How many
  Team chat messages the agent has not read, and why they wait, stands above it in the chat; over a terminal, whose size a line would
  change, it is the first row of the agent's ⋯, with the dot on its button. Either opens them in Team chat. Its row on the phone's Home and in
  Agents says the count (t-14604). Screens:
  `screens/wakes-on-mail-pane-{dark,light}.png` (`scripts/screenshots-no-mail.mjs`).
- **Shell on Windows** (t-6250): the built-in Shell opens PowerShell 7 when available, then Windows PowerShell 5.1, then Command
  Prompt. With confinement on it opens Command Prompt. A custom `shell.toml` keeps its own launch program.
- **"Claude Code in Shell" (ADR-0094):** while a person runs an agent by hand in a Shell, and its machine found that program in front of the
  terminal (never from the screen), the Shell's tile, pane header and phone row (and header) show a quiet chip, "<agent> in Shell" (neutral
  chrome, a terminal icon), and its state comes from that agent's screen rules. The agent is named as its machine names that kind (the list
  Settings → Agents keeps), else by its kind id's words. Its tooltip and accessible name say how it was found and what it cannot see (an
  agent installed as an npm script runs as Node; on Windows a background start stays marked). While that agent runs, the Shell is shown
  as it everywhere it is listed (the sidebar, tabs, tiles, the phone, the palette): its name is made from that agent's kind
  (`claude-code · sky`, in the Shell's own colour) and its avatar is that agent's. What it can do is still a Shell's (it takes no task).
  When the program ends, the name, the avatar and the chip go back to the Shell's. The terminal client names its line the same way and
  adds `[<agent> in Shell]`.
- **Command palette (redesign PR 11):** results in groups (Go to, Agents, Actions, Machines and projects, Tasks, Appearance) in that order, and once you type, each group where its best match ranks; a leading icon per row, the agent's avatar on agent rows, the key where one exists (**N**; since ADR-0068 rung 4 every command of the window is listed, with the key it has now, `keybindings.md`), and key hints in the footer (both hidden on a touch screen). The selected row is an accent tint; arrows and Enter follow the rows as shown. "Nothing matches" is an empty state with a hint. Screenshots: `screens/entry-redesign-palette-*`.
- **Start Helper** (ADR-0096, `helper.start`): starts the default ready agent through the ordinary start window (Settings → Helper);
  a person's other ready agents are listed as **Start ⟨name⟩**. Not offered to a viewer. See `task-board.md` and `settings.md`.
- **Command palette extras:** **Machine: ⟨name⟩** (the machines page, at that machine), **Project: ⟨name⟩** (shows that project's agents; not on a phone), **Allow a new machine to join** (brings the existing window for new machines into view on Home; its own button still opens it and each join is still approved with the number), **Lock** (only when a screen password is set; the same action as the title bar's Lock) and **Settings** (This device). Entries are names and navigation: none carries a secret and none answers a request by itself.
- **Status bar:** machines online, agents, how many need you, cost so far.
- **Home, the fleet console ([fleet-console.md](fleet-console.md)):** a window nobody has arranged opens on a **Fleet** tab in front of the agents' tabs: five live counts as stat tiles (needs you, working, finished, failed, machines online) that filter the tiles, what needs you first as request cards with Allow and Deny for a plain yes or no (a start or a switch to act without asking has **Review**, which opens Review's dialog over Home: #1070), then every agent as a tile (avatar, status pill, no coloured edge) grouped by machine or by project. With no machine, no agent or no link it teaches the next step instead.
- **One terminal in several windows:** a terminal open in more than one window (two machines, or a phone and a laptop) has the size of the smallest of them, so it fits every one; a bigger window shows it at its top left with a thin line where it ends, and gets its own size back as soon as the smaller window closes it. A terminal client on the machine itself still sets the size it wants (ADR-0072; docs/specs/protocol.md, "Shared terminal size").
- **Phones:** a single column instead of this window: the same five counts, what needs you, machines and agents, then one agent (ADR-0067 rung 2, [phone.md](phone.md)). A tablet keeps this window; on a touch screen its terminals get the key bar.

The older three-column description below stays valid for what each area holds.

Agreed layout (2026-11-06). Three columns plus a top bar, shown in the **Focus** layer.

Default state follows `visual-language.md`: the window opens on **Home** (Glance: attention strip + fleet of
live agent tiles). Selecting an agent opens this three-column layout. The right column shows one panel at a
time (Files, Changes, Team chat, Usage as tabs) and can be collapsed; the Machines list is a filter, not a
permanent section. Labels below use internal terms; the UI uses the vocabulary in `visual-language.md`.

## Needs you, loudly

(Under the window shell the card and the banner below do not open: see [The window shell](#the-window-shell-t-3703-adr-0024-amendment-a).)
A blocked agent is never invisible. The Needs you tab, the fleet console, the status bar count, the tab title and (on a phone) the bar at the
bottom always show it; nothing below can hide them. On top of that, **This device** chooses how loud the window is (kept in this browser
only, default **A card over the window**): a card, a small banner only, or nothing extra.

A give the project's leader made that the agent's machine refused until the owner allows typing there (ADR-0155 Amendment B) is listed
in Needs you under the requests, as a notice the person opens, never a card over the window: "The leader could not give "…" to … on
…", with **Allow typing** (the usual one-hour question for that agent) and **Dismiss**. It goes once a grant covering the agent is
listed, after an hour, or when dismissed; the leader gives again. Screens: `docs/ux/screens/give-refused-{dark,light}{,-narrow}.png`
(`scripts/screenshots-give-refused.mjs`).

A flow of the owner's that ends soon, or has ended, is listed last there ([flows.md](flows.md#when-its-time-runs-out-t-15686)).

- **The card** (`AttentionLayer`) opens for a request: for a plain yes or no that is shown whole (the fleet console's `decidableInline`) it has
  **Allow** and **Deny**; for anything else (a request to start an agent, settings, long, several-line or structured text, a hidden
  character, a machine asking to join) it says what and has only **Review**, which goes to the full card; for a start or a switch to act
  without asking, Review opens the whole request in Review's dialog in the card's place (#1070: one Review, not the agent's card and a
  second Review there; the dialog has its own dwell and guards and the window's holds, [approvals.md](approvals.md#start-and-switch-requests)),
  and nothing opens over it until it is closed; closing it leaves the request put off, as Later does. It never cuts what is asked, and it
  is never offered for an agent that waits in its terminal with no request open (the banner and the list carry that). On a phone the bar
  at the bottom does this job ([phone.md](phone.md)), so there is no card. It is the full size of the one request component
  ([approvals.md](approvals.md#one-request-three-sizes)): its title is the ask itself ("codex · teal wants to run a command") with the
  agent's avatar and the machine as a tag, and its buttons are Later, Deny, "Allow always" where offered, then Allow. Screens:
  `docs/ux/screens/approval-dialog-{dark,light}.png`.
- **Not for a request already in front of the person** (t-11727, [agent-chat.md](agent-chat.md) F14): while a request is pinned above the
  composer of an agent's chat that is on screen (at least half of it in view, or for a tall one enough for its title and buttons: not in
  a hidden tab, not scrolled out of its column),
  the card does not open for it and the banner does not count it; one already open keeps its place. It opens as before once that chat
  is closed, hidden or scrolled away. The tab title, the app badge, the reminders' sound and Home still count it.
- **It never takes the keyboard.** It opens only while the window is the one in front and the person is not typing: not with the cursor in
  a field or a terminal, and not within 1.5 s of the last key typed into one. Otherwise it waits, the banner (bottom corner at the end of the line, not modal)
  shows how many wait, and it opens when the person stops. A card that is open stays what it is; a newer request waits behind it
  ("1 more waiting"). Answering or choosing Later continues the already-open queue while the window is in front, with a fresh
  dwell for each attention card.
- **It cannot be clicked by accident.** Allow and Deny do nothing for 600 ms after the card appeared or anything it shows changed (the
  request, the agent's name, the machine's name; the same dwell as the phone bar, restarted by every change), after the person comes
  back to the window (focus, or the tab shown again) and after the link comes back. No answer button is focused when it opens (Enter answers
  nothing), and the link must be up. A request is answered once: a successful answer advances to the next card, and its shared
  answer hold remains while the source list catches up; an answer that fails leaves the card open with a fresh dwell. The card is an alert dialog and says "An agent needs you" in an assertive live region when it opens; a long
  name is cut and wraps, so the buttons are never pushed out of view.
  **Esc, a click outside the card and Later all mean Later**: nothing is sent, and it comes back only through the banner, or is read and
  answered in a Needs you list. The banner is never drawn beside the window's own
  Needs you lists (the side panel, Home, a panel of the layout, the 3D Office), which show the
  same requests, and a phone has none. Under the window shell, while the right sidebar is open its Needs you tab
  draws the requests, so the 3D Office's campus column does not list them again (t-4478, one request never drawn twice, t-4267): its
  Needs you is one line that names who waits (one agent: its name and what its first request asks, "claude · amber wants to run a
  command"; more: "2 agents wait: …" with the first three names and how many more) and opens the sidebar on Needs you, with no rows, Answer or card (a card open there closes);
  closing the sidebar brings the rows back. That line is no copy of the banner. In the Office a state's mark keeps its state's colour
  (Working blue in Just now and on the building tags; [dark](screens/office-needs-sidebar-1280-dark.png), [light](screens/office-needs-sidebar-1280-light.png)). In Just now, a request that left the pending list has a muted history icon and says “Asked earlier”. Only a pending request
  keeps its Needs you mark, even if the same agent has asked again. Nothing about a request is stored anywhere; only
  the two choices of This device are.
- **One floating request at a time.** Away from Home and My machines, requests to join share the same slot as attention and address
  confirmation. The open card, including Review, stays open; next come the requests to join in order, then other attention requests,
  then address confirmation. Each card reserves a line for how many more wait, so a changing count cannot move its answer buttons.
  Later sends no answer and keeps the request in its list. Waiting approvals stay in Needs you until the machine resolves them, even
  if their expiry passes while another card is open.
- **Notifications** (only after the person presses **Turn on notifications** in This device; the window never asks on its own): while the
  window is in the background, one system notification says "An agent needs you"; an option adds the agent's and the machine's name, only when it is a plain name
  (letters, digits, spaces, `. _ - @`, at most 24 characters, one request) and otherwise the generic text. A request that arrived while the
  window was in front and is still waiting when it goes to the background is told about then. It
  never carries what is asked (a request's text, a command, a path, a prompt). A burst is one notification, plus one more with the final
  count when 15 s have passed; a new one replaces the old. Pressing it brings the window forward and opens the card (or, with Banner
  only, the list). It goes away by itself once nothing waits (answered here, on the phone or in another window); while the link is lost
  it stays (t-13718). **Nothing extra** sends none. One computer tells once (t-13718, `net/tellOnce.ts`, Web Locks): while a window of the
  same hub and person is in front, the others in the background neither sound nor notify, and of several in the background one does; a
  window takes part only while its link is live and it is not in safe mode. A request a window was not to tell stays untold there: the
  window that tells looks again once no window is in front, and a window that becomes the one to tell looks again too. Settings changed
  in one window hold in the others at once. A browser without Web Locks, or one whose locks do not answer within a second, tells from
  every window as before. The tab title shows `(n)` and the app badge the count, whatever the choice; once the
  oldest has waited a minute the title also says for how long, `(3 · 20 min) Agora` (the badge takes a number only, so it stays the count).
- **Reminders** (t-5810; Settings → Notifications → **Remind me about waiting requests**: Off, 5, 10, 15 or 30 min, default 10, kept in
  this browser). A request still unanswered after that long is told about again, and again after twice as long each time: with 10 min at
  10, 30, 70 and 150 minutes, then no more. Each request has its own clock from when it started (the machine's time, else when this window
  first saw it; going away and coming back resets nothing), so a new request never waits for an old one's. One reminder covers every
  request due then or within a minute, never one per request, and two reminders are at least a minute apart. A reminder plays the needs
  you sound (by the sounds' own rules), sends a notification while the window is in the background (fixed words only: "A request has been
  waiting for 15 minutes", with the agent's and machine's names in named mode, or "3 requests are waiting, the oldest for 20 minutes";
  inside the desktop app the app's own "… needs you" notification for the agents that wait), and brings the card back for a request put
  off with Later, by the card's own rules (only in front and not while typing, a fresh dwell). Later on the card makes that request wait
  for its next reminder. An answered or gone request stops at once. A request this window sees for the first time when it has waited
  already (the window was opened or reloaded, or its link came back) counts the reminders whose time has passed as given, so the first
  notification is one, not a reminder and a notification at once. The computer's clock set back moves the requests' clocks back with it
  (a steady clock says how much time really passed); one set forward cannot be told from a sleep and counts as time that passed (t-13718).
  The rules are pure and tested with a clock: `net/attention.ts` (`remindStep`, `trackWaiting`, `setBack`), the timer
  `components/useReminders.ts`.

Screenshots in both themes: `docs/screenshots/needs-you-modal/`. Tests: `apps/web/src/components/AttentionLayer.test.tsx`, `apps/web/src/components/reminders.test.tsx`.

## Sounds, and a finished mark that lasts until seen

Both come from what the window already knows (the agents' states and the Needs you list); no message was added. A sound is never the only
sign: everything it says is on screen too.

- **Sounds** (This device → **Sounds**, `#/device/sounds`; kept in this browser only, **off until the person turns them on**, so a window
  never surprises anyone). Two short sounds made in the browser (WebAudio notes, no audio file): **finished** (two soft rising notes) when
  an agent goes from working to idle or finished, and **needs you** (two short notes at one pitch) when an agent comes onto the Needs you
  list (a machine asking to join has no sound: its card has the window's other signs). Each can be turned off and tried (**Play**); the volume is Quiet, Medium or Loud. **Mute this
  agent's sounds** is in the agent's menu (the ⋯ of its pane, its row in the agent list and its phone screen) while sounds are on, and is
  remembered in this browser. The rules (`net/sounds.ts`):
  - never in safe mode (ADR-0114), and never for the agent in the focused pane while the window is in front;
  - only while the window is hidden or not focused, unless **Also while this window is in front** is on;
  - a burst is one sound: at most one a second, the most urgent of the burst (needs you before finished), decided from the clock, not a
    timer, so a background tab cannot add one; each agent sounds at most once per change of its state, and an agent with a request open is
    one thing that needs you however many requests it opens, until it leaves the list;
  - the first look at the fleet (opening the window, signing in again) is taken as it is: no sound for what was already there. A closed
    agent finished only when its program exited by itself with status 0: one that ended with an error (Failed), was stopped (Close agent)
    or was interrupted with its machine has no sound and no mark.
  A browser plays sound only after the person has interacted with the page: the first click or key in a visit (or the Sounds switch)
  starts the audio, and a sound that could not start at once is dropped rather than played late.
- **Finished, not seen yet.** An agent that finishes while the person is not looking at it keeps a mark on its tile (a green **New** pill
  with the check), its row in the agent list and its tab (a small green-tinted disc with the check), until they look at it: its own view
  (the agent or its terminal) in a visible pane while the window is in front, or its full-size view. It also goes when the agent works
  again or waits on the person, and when it leaves the list. It uses the Finished green and its check only, never amber and never a bar
  ([visual-language.md](visual-language.md)), so it cannot be read as "needs you", which keeps its amber dot and floor (ADR-0113). Its
  words, "Finished while you were away. Open it to clear this mark.", are its tooltip and what a screen reader says. The marks are memory
  only: a reload is a new look at everything. A look also takes the mark away in the person's other windows (t-13484, `net/readMarks.ts`):
  the hub keeps when each agent was last looked at, for the person only. A window sends its looks together after 15 seconds or when it is
  left, not one whose agent works again by then, and reads when it is looked at again or its link returns. Closed agents cleared on the
  phone, or on a hub that cannot forget them, go in the other windows the same way. An older hub leaves each window its own.
  A look's time is the hub's and the turn's end is the machine's, not corrected: with a machine whose clock is behind by more than its
  last turn took, a look at the turn before counts for the new one in another window. Screens: `docs/ux/screens/finished-mark-{dark,light}.png`,
  `docs/ux/screens/sounds-settings-{dark,light}.png`. Tests: `net/sounds.test.ts`, `net/finished.test.ts`,
  `components/agentAlerts.test.tsx`.
- **Finished and idle** (t-17930; `net/idleTold.ts`, `components/useIdleTold.ts`, `components/IdleNotice.tsx`). Two minutes after an agent
  this window saw at work came to rest, one short line says "agent-5 has finished and is idle", with the number of the card it held while it
  worked, if it held just one, and **Open**. It stands where the window's short notices stand, takes no focus, uses no amber and goes after
  8 seconds; that time runs only while the window is in front and neither the pointer nor the focus is on it. Several are one line ("3 agents
  are idle"; Open shows them in the list the ring of agents opens, and goes Home on a phone), joined while it is on screen, and a new line comes at most once a minute.
  - In the background the browser's notification says it instead, where the person has notifications on (its own tag, so it never replaces
    "needs you"; names only when they chose names); without notifications the line waits until they are back.
  - One that is due while the minute since the last line runs is asked the same questions again before it is said. After a computer slept the
    window first takes in what it missed, and an agent that stopped anew meanwhile waits its own two minutes.
  - An Agora window has to be open for it, in front or not. With the browser closed nothing is told, on a phone either.
  - Told once for each stop. The two minutes wait while the agent has a job of its own, a helper at work or an unread message (at most ten
    minutes for a message), and start again after it. Never told: a helper (its starter gets its end), an agent the person looked at since,
    one that waits for the person, ended or failed, and what the window finds at its first look or after a lost link.
  - The choice is **An agent finishes** under **Tell me when**, on from the start and always shown, since the line needs neither sounds nor
    notifications. The sound still comes at once.
  - Tests: `net/idleTold.test.ts`, `components/idleNotice.test.tsx`.
- **In the desktop app** (M6.7; ADR-0048 Amendment A, Accepted): **App notifications**, a card in Settings shown only inside
  the app (`#/device/app-notifications`), **off until the person turns them on** and kept in the app's page storage. It has one switch
  for when an agent finishes and one for when an agent needs you. It uses the same events and the same rules as the sounds
  (`net/desktopNotify.ts`):
  - never in safe mode;
  - only while the window is hidden or not focused. A notification while the person is looking at the window says nothing they cannot
    see, so there is no "also while in front", and the agent in the focused pane is notified only while the window is out of focus;
  - that an agent finished is told two minutes after it stopped, by the rules of **Finished and idle** above (t-17930); one whose program
    ended by itself with status 0 is told at once, since nothing wakes it again;
  - one request to the app every 2 s at most, what came meanwhile going with it, each agent once per change of its state.

  The page sends the app only the kind, the agent's id and its name when it is plain (the Needs you card's rule). The app writes the
  words itself ("claude · amber finished.", "An agent needs you.", "3 agents finished.") and holds to the same rules again. It brings
  the window forward and opens the agent when the notification is clicked (`apps/desktop/README.md` says what each system does). The
  app's own count of approvals waiting stays always on. Inside the app, the Needs you card's browser-notification switch is off and
  points to App notifications. The page first asks the app once, with no event, whether it has the command; an app built before
  App notifications refuses, and there the card is not shown and the browser's switch stays as it was. Muting an agent's sounds does not mute its notifications
  (the terminal client has no mute either).
  Screens: `docs/ux/screens/app-notifications-{dark,light}.png`, `docs/ux/screens/app-notifications-needs-you-{dark,light}.png`.
  Tests: `net/desktopNotify.test.ts`, `components/appNotify.test.tsx`; the app's side in `apps/desktop/src-tauri/src/notify.rs`.
- **In the terminal client** (`agora tui`, M6.7): the same two signs from the same rules (`crates/agora-tui/src/alerts.rs`, ported from
  `net/finished.ts` and `net/sounds.ts`): an agent *finishes* when it goes from working to idle or finished and ended cleanly; it *needs
  you* when it comes onto the Needs you list (a request waiting, or blocked in its terminal on a machine that is online, as the list's
  `!` says), once until it leaves the list; the first look (the client just started) is taken as it is, and a machine asking to join
  has no alert. What differs, since a terminal is not a browser:
  - the alert is the terminal's own **bell** (BEL), **on by default** (the person's terminal already decides how a bell sounds or
    whether it flashes); and, **off by default**, a **desktop notification** asked of the terminal: `OSC 9` (in the terminals that
    implement it, iTerm2, WezTerm and Ghostty among them) or `OSC 777 ; notify` (foot, WezTerm and Ghostty among them), only one of the
    two, so a terminal that knows both shows one; a terminal that knows neither ignores it. Its title is the product name and its text a fixed phrase in the person's language ("claude · amber finished",
    "… needs you") with the agent's name made safe: no control, bidirectional or invisible character and no `;`, at most 40
    characters. Nothing at all is written when the client's output is not a terminal. Inside tmux or screen a notification needs their
    pass-through; the bell works as it always does there;
  - the client cannot tell whether its window is in front, so it takes it as in front: never an alert for the agent in focus (the
    active tab, or the pane in focus of a tiled layout), and an alert for every other agent;
  - at most one alert every **2 seconds** (a bell or a notification is louder than the web's soft notes), the most urgent of a burst
    (needs you before finished); one that waited is given only if it still holds and its agent is not in focus by then;
  - no volume, per-sound switch, per-agent mute or safe mode here.
  The **finished mark** is a green `✓` in the marker place of the agent's row in the list (before its name, where `!` and `•` go; the
  theme's Finished colour under a theme, checked to read on its list; plain without colours; never the attention colour), and the inspector says "Finished while you were away. Open it to clear this mark."
  It goes when the agent is on screen (its tab in front, or a visible pane of a tiled layout), works again or waits on you, or leaves
  the list; it is kept in memory only. **Settings** are in `tui-settings` in the Agora folder (`$AGORA_HOME/tui-settings`, else
  `~/.agora/tui-settings`, beside `tui-theme`), one `name = value` a line, `#` for a comment: `sound = on|off` (default `on`) and
  `desktop_notify = off|on|osc9|osc777` (default `off`; `on` is `osc9`); a file over 4 KB or a value not known keeps the default. The
  command palette's **Turn the bell off** / **Turn the bell on** changes `sound` at once and writes the file again (with both settings,
  comments not kept). Tests: `crates/agora-tui/src/alerts/tests.rs` (the transition table, the mark, the gate, the settings, the
  payload), the mark's render tests in `crates/agora-tui/src/app/tests.rs`, `tuicmd::tests::alert_tests`.

## Top bar
- Scope selector (all machines or one project); connected node count.
- Approvals indicator with count; opens the approvals queue (`approvals.md`).
- Global kill switch (stop all agents) behind a confirmation.
- The icon bar offers **Office**, **Settings** and **Machines**. A page outside the shell has links to Settings
  and Machines. Its **Map** button on a desktop opens the 3D Office over the window (ADR-0129).
  **Back to the window** or Esc leaves the Office place open.
- **Settings** is a place of the window with its sections in three groups (t-11054, [settings.md](settings.md)); on a phone a list of the same sections, each opening as its own screen (t-5516). The section heading and scope precede its cards. Setting rows put the name and hint at the start and the control at the end.
  - **Name and fingerprint:** the device name as the machines' lists name it (its browser and system, then the end of its id: "Chrome · Linux · cfab"; the whole id in its tooltip, t-5434) and the fingerprint in mono; the pill says how many machines trust this browser ("Trusted on 2 machines", or "Not trusted yet"); while a machine does not trust it, **Ask another device to approve** with its outcome, and the `agora node trust` command.
  - **Appearance:** the colour scheme as a segmented control (System, Dark, Light; the same choice as the title bar's buttons) and the language; **Edit theme**, the gallery and theme sync under **More**.
  - **Needs you:** the attention mode as a segmented control (Card, Banner, Nothing extra; arrows move and choose); notifications in the background as a switch that asks the browser for permission only when it is turned on, disabled with the reason when the browser blocks or has none; once on, a second switch adds the agent and machine names, with what they may show.
  - **Passkey:** **Add a passkey** in the card's head; from another machine with a screen password set, a password field first (the button waits for it).
  - **Screen password:** a "Set" or "Not set" pill, an aligned two-column form (current password when one is set, new, again; at least 8 characters and the two must match), and the idle lock as a select.
  - **Your other devices:** list rows with a system icon, the name, the fingerprint in mono and when it was last used as a date written in the window's language ("today, 9:32 PM", "yesterday, 7:40 PM", "Oct 13, 9:40 PM"), and a trust pill (waiting for your approval in amber, trusted on its machines in green, not trusted or removed in grey). **Remove** is a red ghost button, offered only from a browser a machine trusts and never for a removed device; it asks first, in a dialog with the device's name, **Keep it** first (and focused), and **Remove** in red.
  - **Agents:** for one machine at a time (a segmented control, or a list beyond four machines), a grid of kind cards with an avatar in the kind's colour, how it runs and the settings it takes, a red bolt where it offers "Don't ask", and a dashed card for one the machine cannot find; opening a card shows the values each setting accepts, its options (the one that skips permission questions labelled) and the missing program.

  A section has an address: `#/device/<section>` (the sections of [settings.md](settings.md); older words such as `passkeys`, `lock` and `device` land on the section that holds them now, `machines` on Machines). Every section on demo data, in its groups on one sheet and nothing sent anywhere, is at `#/gallery/settings` (its visual-regression baseline and screenshots: `screens/settings-redesign-*`). The web window has no notion of "the machine this hub runs on", so there is no "This machine" section.

## Left column: navigation
- **Projects** tree. Each project expands to its agents and non-agent terminals (servers, tests, logs).
  - Agent row: kind, instance number when several of the same kind exist, state badge
    (`working`, `blocked`, `done`, `idle`, `unknown`).
  - Project row shows a rollup of the most urgent agent state.
- **Machines** list: node name, OS, connection status.

## Center: selected item
- Header: agent name, machine, selected folder/branch.
- Mode toggle per agent: **Terminal** (native agent UI) and **Chat** (structured view, L2/L3 only).
- Inline approval cards for blocked agents (above the content, so they never scroll away): the card size of the one request component,
  the ask whole. A pane narrower than 360 px draws it in the row size with the buttons under the text, never squeezed beside them
  (`docs/ux/screens/approval-terminal-*.png`, `approval-narrow-pane-*.png`).
- **Chat agent (structured, ACP):** a log that reads like a coding tool, in a centred column (760 px in Nightfall, ADR-0024 Amendment D decision 8; today's 60rem in a flat theme; the composer centres on the same column, and in Nightfall the chat's boxes (steps, diffs, the plan, the files-changed foot, the composer card) carry no line, its chips are pills and Send is the round brand gradient; the phone keeps today's until N7) under a header row: the state as the kit's status pill with its running time (tint, shape and word; the mark breathes while it works), the context bar and the tokens used, then the plan limits button and **History**. In a pane the limits button is the pane's own (its meta row has it), so the chat bar draws none (t-11614 M5); the full-size view's chat bar has it. This row is the only place a live chat agent's state and tokens are shown in the window: the full-size view's and the pane's headers leave them out (a terminal agent, and a closed chat agent whose row has no state, keep theirs there). The phone draws no chat bar (M6): its top bar says the state, a context at 80% or more after it, its usage dialog starts with "This conversation: Context 31% · 78.3K tokens used · running 12 min" (in every frame), its context in the risk tone at 80% or more as the meter, and **History** is in the agent's ⋯ menu. The person's requests are bubbles on the right in the accent tint (no line in Nightfall; a flat theme and the phone keep the accent line; a waiting or unsent one keeps its dashed line), with Copy and their time in one quiet row under the bubble, outside it, so a one-line request is a one-line bubble (t-11614 F8): with a mouse the row shows on hover or while Copy has the keyboard, on a touch screen a press on the message shows it, and what the machine says of the prompt ("Waiting", "Not sent") is always in sight; a request for permission that waits is drawn in the needs tint (two soft tints of one lightness); everything the agent says and does between two requests is one **turn** in the same reading column, with no avatar, name, model or time drawn (the page's head says whose conversation it is; a screen reader hears the name as the section's; chunks of one reply are joined and grow in place while it streams). Tool calls in a row, and what the agent thought between them, are **one work line** (ADR-0138 Amendment A, t-16001): a thin bar per step in that step's kind colour (red for a failed one), what was done in one sentence ("Thought, read 2 files, ran a command", in red ", 1 failed", which is never shortened away with the words before it), and under it the last line the last call printed if that one failed. A kind's calls that still run say so in the window's words for what an agent is doing now, ADR-0161, and a group whose turn is over never says it runs (t-11614 F9). The step that runs now stands under its line, or in its place when it is the first: a ring, "Running a command", the command or file, how long this window has seen it run, and the last line it printed. A press on the line opens the steps, one line each; every work line starts folded, and only one right before a request that waits for you, or whose agent ended with an error, opens by itself. A line the reader opened stays open while its steps go on and end. Opened, each step is a row with a bar in its kind's colour (read and fetch blue, search violet, edit, delete and move amber, run green, think and other grey, a failed call red: the colours are only for these lines and always sit beside the verb), then the verb in the window's words ("Read", "Edited", "Ran", "Searched") and the file as a dim folder and a bold file name or the command in mono, when the agent's own title says no more than that (a title that says more is shown as written), and a fold with its input. A title that is only the tool's bare name (`Bash`, `exec_command`, `apply_patch`) is not a title: the row says what the call did, and the name is shown in the fold beside the input. A call that ran code reads "Ran code" with the code's first line, a finished plan step reads "Planned", and a call the window has no word for, with nothing saying what it was about, keeps its tool's name. The work line never says a tool's name or a line of code. Two or more reads in a row that finished are one row, "Read 3 files: a.ts, b.ts, c.ts", which opens to each read as its own row; a read that failed, runs or waits keeps its own row. An edit whose diff the agent sent stands in sight under its work line as a card: the file, how much changed, the lines (line numbers, +/- glyphs and bars, and between two parts of the file a thin gap with the function's name if the change says one; a long change folded) and, in a pane whose window has Changes, the way to them there. A work line shows its first three changes as such cards; the others stay in their steps' rows and the line says how many ("2 more changes inside"). A diff no step claimed is its own card. At the end of a turn that changed files, also while it runs, **one quiet line** says how many with totals and names each once (a press goes to its change) and, in a pane, opens the review screen; when more than one turn changed files, or one that is not drawn did, one more line at the log's end does the same for the whole conversation. With a node that speaks the rich form (ADR-0090, capability `chat.rich`) a tool call is ONE row that changes in place (never a second row): a status mark (a spinner while it runs, a hollow ring while it waits, a tick, a cross), how long it took, the files it touched as chips, and folded what it printed (the last 12 lines, the rest on request); what a failed call printed is shown open under its row on the red tint, also when the call fails after it was drawn, and the step's row says "failed". What the agent thought is one of the steps, with how long and its words under it as plain text; a thought alone is a work line of its own ("Thought for N s", "Thinking…" while it goes on). A request for permission is a read-only record in the turn ("Asked for permission", "Permission given", "Permission refused", "Not answered") with a way to the pinned bar; it never answers anything. An older node's conversation is drawn exactly as before. The pending approval is pinned above the composer; in a pane shorter than 400 px (header and composer included) it is one row so the log keeps its room (#1082): the ask whole with Deny and Allow beside it where `decidableInline` allows and the card is at least 30rem wide (480 px at the default text size, larger with larger text, as the callout's own breakpoint), otherwise the title and Review, which opens the whole card in place (a start or a switch: Review opens its dialog); "always" is never answered from the row, and the dwell starts again whenever the row and the card swap (screens: `docs/ux/screens/polish-redesign-chat-short-*.png`). Markdown: headings, lists, tables, inline code, code blocks with a language label, "Wrap lines" (off at first), a copy button and syntax highlighting (the file viewer's highlighter), and **links only for http(s)** (`javascript:`, `data:`, `file:` and addresses with credentials stay as text); raw HTML is never drawn. A table, a quote and a code block have no frame: a table has a line between its rows, the other two stand on a ground of their own (a theme that gives code blocks a line still draws it). One that is wider or taller than its place is a stop for the keyboard, with a name, only while it can be scrolled. A link says where it goes, as a terminal's does (F2540, t-5210): while the pointer is over it or it has the keyboard's focus, the address it opens is shown at the conversation's bottom edge in the terminal's link hint, and it is the link's tooltip (the desktop app has no status bar to show it); and words that read as an address (a scheme, or a host name with a dot) but name another host than the link opens are drawn as the address it opens, so `[https://github.com/…](https://elsewhere.example/)` reads **https://elsewhere.example/**. Plain words, a file's own name (`README.md`, `Cargo.lock`) and a path that starts with a folder (`src/main.rs`) stay as written. Full timestamps are on hover; a date separator marks a new day; errors are notices with a warning icon. The plan is a card with a numbered list; with the node's step status it ticks the done steps, marks the step in hand (a dot, weight and `aria-current`) and draws a progress bar; an older node's plan is the plain numbered list. While the latest plan has steps not done, one quiet line sits right above the composer, a bar per step (twelve at most: done, in hand, to do), the step in hand and "1 of 2 done", and pressing it goes to the plan's card (a screen reader hears "Show the plan:" before the same words); it steps aside while that card is whole on screen, goes when every step is done or a minute after the turn ended, and a conversation opened between turns shows none (t-11614 F10). The request above the composer and a request's record in the log stand on their tint, with no frame (t-16001); the request's words, buttons, order and place are as everywhere. An empty conversation is centred in the log, which stands at its top until the first line however low the pane is: the agent's avatar, "Tell {name} what to do", and up to three of the commands the agent itself offers as chips that put "/command " in the box and focus it, sending nothing (with none, the title alone; F12). While the agent works and no work line already shows its running step, the log ends in a line that says the call it runs now and how long this window has seen it run ("Running a command · 12 s", the seconds not read out), or "Working…" when no call runs or the node says nothing per call (t-11614 F11). A reply's Copy and time show as a request's do: over its top corner on hover, and on a touch screen in a row under it once it is pressed; under the last words of a finished turn the row has its own place (over the top corner when the turn's line of changed files follows) and also says how long the turn took ("took 1 min 12 s"). The log follows new entries only while the reader is at the bottom; scrolled up, a **Jump to latest** pill counts what arrived. A window or pane resize (or the composer growing) is not the reader scrolling: a log that follows stays on its newest entry. Opening a fold or going to a file's change keeps what the reader opened in view, and the log leaves the tail if that takes it off its bottom. At most 120 items are drawn at once, **Show earlier** adds 120 more and keeps the reading position. In a viewer's window (ADR-0106, #1140) the composer has no box to type in and no Send: it says "You can watch here. A member or the owner talks to this agent.", its empty log does not ask them to tell the agent what to do, and its menus show what the agent runs with, their choices off. The composer is multiline (Enter sends, Shift+Enter a new line, input-method confirmation is not a send; Send's tooltip, the box's description and Settings → Keyboard say so) with a **+** menu (images, commands, the large editor) and the Mode and Model menus the agent reported and, read-only, what this device chose at start (an effort). With the agent's own settings (`AgentSessionConfig`) the menus are those settings (model, **Effort**, mode, the rest under **More settings**; t-16001: each chip shows its value alone, the model and its effort share one chip and one menu, and the mode is last, so what the agent may do without asking stands beside it; on a phone one chip holds them all); choosing one sends `AgentSetConfig`, also while the agent works. A choice the node marks as acting without asking (a mode such as Bypass Permissions, marked "does not ask") is an ordinary choice that is sent like any other (ADR-0090 Amendment A): the machine answers that it needs the owner's approval, the control says **Waiting for your approval** (it shows no new value meanwhile) and the machine's request appears above the composer as a short card (the setting and the choice with their ids, then the folder) with **Deny** and **Review** (redesign PR 5); Review opens the machine's whole card in a dialog, written from its rendering with the real option and value ids beside the agent's names, with **Deny** and **Allow**; Allow signs the decision on this device (`agora-approval-skip-v1`). Allow is only in Review and stays off for a short dwell from the moment it opens (a visible bar and "Read it first"), one click sends one decision (both answers wait a few seconds after it, and stay off while that answer is on its way or once it went, on every surface: #1048), Deny and Allow both wait for the same dwell, on its card and in a freshly opened Review, so neither a card that comes in under the pointer nor a double click on Review answers anything (#1070), nothing is focused for you, and the attention dialog and the phone bar never answer it inline: it is read whole in its card on the phone too. Applied: the controls show the **Acts freely** sign right beside the Mode menu as a red-tinted tag, the bolt alone with no words as everywhere (an agent started that way shows it there for its whole life; with no Mode menu it leads the row; its accessible name and tooltip say "with your approval" only when this window saw that exact value approved; after a restart, a resume or the agent's own switch it says only that the agent acts without asking) for as long as the agent's current mode or setting is one that skips, and it goes when the machine reports a safe value (switching back never asks). Denied, expired or withdrawn (also when the agent ends or restarts, which removes the card at once): the control returns to its previous value and says so. A policy that forbids it (`agent.option_forbidden`) is said in words and the choice stays marked "not allowed on this machine". The window cannot read a node's capabilities, so it answers such a card only for a machine that has answered a switch with `agent.approval_needed` in this session (any other card is read-only with a note), and a card of a shape it does not know (including one without the node's `skips: true`) says "update your window", signs nothing, and can only be dismissed locally. What was heard and answered is forgotten on every new connection. An approved switch whose report comes late is not called declined: the control says it waits for the agent, and after 20 seconds that the agent has not confirmed yet. Typing `/` opens the agent's slash commands (arrows, Enter or Tab to choose, Escape to close); a choice only puts `/name ` in the box. The composer ends in a round button, as in other coding tools: an arrow up is **Send** (filled in the accent when there is text, quiet when there is none), and while the agent works with nothing typed it is a square, **Stop turn**; with something typed Send, which queues the prompt, is back in its place and Stop turn stands before it (t-16001); both are named in words for a screen reader and in their tooltip, and they keep the bottom-right corner however the menus wrap (screens: `docs/ux/screens/composer-round-send-*.png`). **Stop turn** ends the turn only (the agent stays; it is not Stop agent; **Close agent** and `/exit` end the agent, after a confirm). It says **Stopping…** at once, keeping the button unavailable after acknowledgement until the turn ends (or for eight more seconds if its end never arrives, then permitting a retry without claiming failure); a failed stop's note belongs to that turn and goes when it ends or a later prompt is sent. **Waiting for you** on a work line belongs to the turn that waits, never to an older turn merely because it held the conversation's last tool call. A prompt sent during a turn waits: its bubble says "Waiting" and a line above the composer says "1 queued" with its text and **Drop the queue**, which asks first because it also stops the turn; a prompt the node dropped reads "Not sent". The window cannot read a node's capabilities (the snapshot has none), so it goes by what the node sent: rich entries, settings or commands, or a prompt answered in the rich form. History: the node replays the last 500 entries or 256 KiB of the conversation from its memory on every (re)connect of a window; it is gone when the node restarts. Not available: editing the last prompt, and (for an older node) everything that needs ADR-0090.
- **Terminal agent:** the header keeps the state and the changed-file count on **Changes**. Open **About this agent** in ⋯
  for its machine, folder and branch, or usage for elapsed time and tokens. The terminal starts below any warnings.

## Right column: project context
- **Files**: lazy tree of the project checkout on the selected agent's node. Badges for added/modified;
  lock icon for files under a lease.
  Built today (web, read-only; `apps/web/src/components/FilesView.tsx`), in the Files window and in the Files pane (the pane's **Files** view or its **Show…** menu, or Split right for it beside the terminal):
  - The tree marks each changed file with its status letter, and each folder that holds one with a dot. "N changed" lists only
    the changed files, and a name filter searches every file listed so far; past 500 it says how many there are.
  - A file that is not shown says why: private, not text, too large, no longer there, or a link that leads out of the folder.
  - Open files are tabs. The path bar's folders open the tree down to the file.
  - The file shows with line numbers and marks in the gutter (added, changed, removed above). It is read again, with its marks and
    the open folders, whenever the node's count of changed files or of their lines, the last commit or the agent's state moves, and when its
    tab is chosen; the text stays until the new one is there. By itself a view reads at most once in 5 s, longer after a
    large read (about 8 KB a second for one view) unless the agent's state moved, never while the page is hidden or its last read is on its way
    (`net/readAgain.ts`; the same for Changes and the File manager). The text is drawn a screenful at a time.
  - Ctrl F finds in the file (a query with a capital letter matches case exactly; otherwise every case form matches, Turkish `i`/`İ`
    and `ı`/`I` included). `/` filters the tree. The whole file can be copied.
  - The tree is one Tab stop: arrows move between the items shown, Right opens a folder and goes into it, Left goes back up and
    closes it, Home and End go to the ends.
  - When the changes are larger than 512 KiB, a machine that names every changed file (ADR-0071) still marks each one. From an older
    machine the files after the cut carry no mark, and the tree says so with the machine's count.
  - In a narrow pane the tree sits above the file.
  - Syntax colours (highlight.js, loaded on demand) for files up to 128 KiB in about 25 languages, chosen by file name.
  - A file or folder another agent of the project holds (a mesh lease) carries a lock at the end of its row; its tooltip and name say
    "<agent> holds it until HH:MM". A lease on a folder marks what is below it too; the agent's own leases are not marked. Built in the
    Files window (from the Agents list), the Files pane and on the phone (t-4158).
  - Not built yet: editing.
- **Changes**: workspace diff summary (+/−); shared folders appear once and have a shared-folder label. No per-agent attribution is implied. A row is titled by what a person names the change by, never a path (t-5389): a shared folder by its project (else the folder's name) with its branch, an agent's own folder by the agent; its second line is the machine, then "Shared folder" or the agent's branch, then the path cut in the middle (whole in the tooltip). Opens the review screen (`review.md`).
- **Mesh**: project channels with unread counts; task board progress (`task-board.md`).
- **Usage** (t-10475): the Usage place's All plans page in one column, as the phone draws it (ADR-0024 Amendment B S6): the source line, the plan and token summary, the plans as cards under a **Plans** head, then **Tokens by project**, the fullest contexts and each machine's **Subscription accounts** (its default login, ADR-0149). Meters are 6 px and fully rounded: the accent below 80 percent and amber from 80 percent, the quota warning family. A machine's CPU, memory and disk are the machines page's and the icon bar's machine health, no longer a section here. With no plan reported yet it is the kit's empty state. No money: most people pay a subscription, so a dollar figure is not shown in headers, cards or summaries; what an agent itself reports about cost sits behind a disclosure inside Usage ("may not reflect your plan"). **Plan limits** (ADR-0091) are what the tool itself reported, never worked out: one progress bar per tool and window ("Five hours", "Seven days", "N minutes") with the percentage, the reset time (relative and absolute, in the window's timezone) and "Observed N minutes ago"; amber from 80 percent, stronger from 95. A window past its reset time says "Reset" (the old percentage is not shown); a reading older than the window itself says "Out of date"; kinds known to have plan limits that reported nothing get one quiet line ("No limit information from this tool: Claude Code"), never a block per machine, and other kinds show nothing in that summary. An agent's card and row carry a small "Limit 82 %" chip from 80 percent (a fresh reading only), and the start window shows a hint, never a block, when the chosen kind's window is at 95 percent or more. One clock for all of it, ticking at most every 30 seconds. No money. The owner's **Subscription accounts** section shows the default login for each machine, with an explicit status for offline machines and unavailable information. Observed plan limits remain readings from the machine. A newer default login or a separate account can differ from the one that produced the reading.

  In the window's Usage place and its phone and side-panel views, each plan card shows its window bars alone (t-15766); the pair of rings
  that repeated them stays where there is no room for bars, in the chat bar and Plan limits. The
  inner ring is five hours and the outer ring is seven days. The window labels, percentages and reset information give the same facts
  as the arcs, including when a reading is missing, reset or out of date. Machines with the same owner-named group for a tool appear
  on one card, using that group's freshest reading for each window. Observations without a unique group appear by tool and machine.
  Machines of one login also fold into one card by themselves while their readings agree (same reset times, fresh samples taken
  within two minutes of each other, percentages within five points; ADR-0156 Amendment A): the card says "Same account on" and names
  them, gives the reason in one line, and shows each machine's own reading under "Usage by machine". **These are one account**
  keeps a card folded whatever the readings say (a note appears when they differ) and **Not the same account** keeps two machines
  apart; both are kept per person and follow them to their other devices. The fold is display only: the terminal client's Usage panel
  folds machines whose readings agree the same way (the same golden cases as the window; it has no owner words), and so do the warning count, the status bar and the phone's plan fact (they count folded cards), but the
  project's plan chips and routes still count machines one by one, and a machine in an owner-named group is never folded again.
  The gauge button in a running agent's pane opens Plan limits, with compact rings and the time of each observation. The figures
  are shared readings for the tool on that machine. Agents without a reading say so. Token use is shown separately.
  Beside it, while the agent's machine measures it (ADR-0197), a quiet **12% CPU · 1.2 GB** says what the agent uses; pressing it opens
  a small panel with its processor share, memory and the most so far, processes, those left running after it, the programs that have run
  longest and when it was read. The agent shown full size has it in its bar too. A reading over two minutes old is drawn in italics; a
  pane under 352 px, or a full-size window under 640 px, leaves it out (t-11669 step 3,
  `docs/ux/agent-resources.md` section 4).

## Other screens
`review.md`, `approvals.md`, `task-board.md`, `onboarding.md`, `settings.md`.

## Links in the desktop app
The desktop app shows no address, so its window stays on the hub's page and its own connect screen. A link that opens elsewhere (a
conversation's link, a terminal's link, a GitHub or licence link in Settings) opens in the person's own browser when it is an
`http` or `https` address the system's opener takes (`agora_platform::is_openable_url`); anything else does nothing. The app never
opens a second window. A preview cannot show in the app, so its Preview pane says previews open in the browser and offers **Open
Agora in the browser**: the app opens the hub's own address there, and the person opens the preview from that browser's Preview pane
(ADR-0048 Amendment B, `apps/desktop/README.md`). No entry ticket is handed to another program. A browser that does not trust the
hub's certificate shows its own certificate warning first, as on any first visit to the hub's address (`docs/guides/remote-hub.md`).

## Principles
See `experience.md`. Command palette, attention flow, and fleet view are part of this window.

## Start an agent (ADR-0052)

One window: **Machine**, then **Working folder** (a known folder in one click, or a typed path), then **Agent** and options. Choosing the folder shows the resolved folder, branch and the rule that nothing is changed before anything starts.

Private changes to a system prompt stay in memory if you switch choices before starting. Choose the same machine,
folder, agent kind, Helper and prompt version, then **Continue editing**. No draft selects a prompt on its own.
Turning off **Edit for this agent only**, locking, signing out or reloading the window forgets the edit.

A known folder its machine cannot open (moved or deleted, t-6195, #1269) is never filled in: the window looks at the folder it would fill
in on its machine first, as **Browse** does, and fills in the next known folder instead. A folder the machine reported missing at its
start is skipped without a look. Such a folder is listed last under the known folders, marked **Not found**. **Browse** on a path that
is gone opens the nearest folder above it that the machine can open (else its home) and says so.

The owner can take a known folder out of the list (ADR-0157 Amendment B): the × at its row's end (named "Forget <folder>") forgets it, at once for a row marked
**Not found** and after a question for any other ("It is listed again when its machine reports it."). The hub stops listing that
machine's folder at exactly that path, in every window; the machine's files are untouched, and a folder its machine reports again is
listed again. Add a project's known folders have the same ×, always with the question. A member's or viewer's window has no ×. It is a
button, not a ⋯ menu: the rows sit in a modal dialog, where a menu list gets no pointer and its Escape would close the dialog.
Screens: `docs/ux/screens/forget-known-folder-{dark,light}.png`, `forget-known-folder-ask-{dark,light}.png`.

On a window 900 px wide or more (t-4533) the start window is wide and in three panels side by side, each with a title band and its step:
**Where** (the machine, the folder and its options), **Agent** (what to start with, then which agent) and **Settings** (the earlier
conversations when one is continued, the account, the kind's settings and the permissions). Before a folder is chosen the other two say
"Choose a folder first", and the window keeps its size. Each panel scrolls by itself and none of them stretches past its end. A notice or
refusal goes under the panels, and the footer spans the width.

![The three panels, dark](screens/start-redesign-agent-dark.png)
![Continuing an earlier conversation, light](screens/start-earlier-light.png)
![Skipping permissions, dark](screens/start-redesign-noask-dark.png)

**On a narrower window** the same three steps are one under the other with one open, and on a phone the window is the screen. A step's
head opens it; the open one stands on the accent's tint, and a closed one says in a word or two what is chosen there ("laptop · shop",
"Codex", and **Skips permissions** in red first). Choosing the folder opens Agent; tapping an agent, or **Continue one**, opens Settings
(the keyboard, which moves through the agents, stays). A folder that still needs an answer keeps its step open, and its closed head says
**Needs your answer**. The button that takes the folder is in the footer and names it (**Use shop**), so it is in view however far the
folder list is scrolled. While a touch keyboard is open the window is what the keyboard leaves of the screen: the title and the closed
steps fold away and the field being typed in goes to the top with what belongs to it, above the footer's buttons.

![Phone, the agent](screens/start-redesign-agent-phone-dark.png)
![Phone, a new folder above the keyboard](screens/start-new-folder-phone-light.png)

Screens: `start-machines-*`, `start-browse-*`, `start-earlier-*` and `start-redesign-{agent,missing,confirm,noask}-{dark,light}.png`, and on a
phone `start-{browse,new-folder}-phone-*` and `start-redesign-{agent,confirm,noask}-phone-*` (`scripts/screenshots-start-window.mjs`).

- **Machine** is a switch of the online machines, the chosen one filled, each with its system's outline (Linux, macOS, Windows; the plain
  machine for any other) and its name; one tab stop, the arrow keys move and choose. More than three machines, or names too long to stand
  side by side, are a list instead, each with how many agents run there.
- **The chosen folder** is a box with its path and branch; its coloured start, **Change**, goes back to choosing. What the agent does there
  (it works in the folder, or in a copy of it) is a note under the box. What a checkbox means is behind the (i) beside it.
- **Start with** is a card each for **New conversation**, **Continue one** with how many the folder has, and the plain **Shell**, which is
  apart from the agents because it is none.
- **Which agent** lists the kinds in two tabs, **Installed** and **Not installed**, in rows of one size: the avatar, the name, and **Chat** or
  **Terminal** (Chat for a structured agent, ACP or an adapter). The installed ones are one radio group with one tab stop: the arrow keys
  move and choose, Home and End go to the ends, and each row is named by the kind's name alone. A pin keeps an agent at the top, in this
  browser (`agora.start-pins.v1`). More than five agents have a search, which filters both tabs as one types. An agent the machine cannot
  find cannot be chosen; its row opens to say why (the missing program by name, ADR-0069).
- **Earlier conversations** (ADR-0154): each row has its title, the start of its id and when it was last written to. One an agent holds cannot
  be chosen; the end of its row, **Go to its agent**, opens that agent. One written to a moment ago is marked in red, "This conversation
  may be open elsewhere", with the reason behind its (i).
- **The kind's settings** (ADR-0066): a setting with a few values is a switch with all of them in view; listed models, or more than six
  values, are a list that opens down, or up where there is more room; a model the machine does not list is typed, with what to type behind
  the (i).
- **Permissions** are two rows of one box, **Asks for permission** and the kind's option that skips them (**Skips permissions**; words that
  hold for every agent, whatever its own tool calls it). Asking is always the default. Picking the other only opens a dialog, every time
  ("Let the agent act without asking?", with **Keep asking** as the focused
  main button and **Skip permissions** in red; **Start** waits while it is open, ADR-0059). Once confirmed its row is red (ADR-0102:
  acting without asking is red, never amber).
- The footer's second line is what the button will start: the machine, the folder, the conversation and every setting that is not the
  default, with **Skips permissions** first in red.
- Beside the buttons a preview line says **Will appear as codex · …** with a letter avatar: the agent's name starts with its kind, and
  its colour comes from the id the machine gives it when it starts, so the window does not show one before.
- A refused start, a failed folder listing and a folder outside the task's project are said in red.
- **Account** (ADR-0134 decision 4, the owner's window only), for a kind the machine can start in an account of its own: a list of the
  machine's accounts for that kind, each by its owner's label and a hint of its state (**signed in**, **needs sign-in**, **not checked**,
  **cannot be checked**; a hint, never a promise). The first entry, the default, is **This machine's choice (Work plan)** (or **The
  tool's own sign-in** when the machine chose none) and sends nothing, so the start is exactly what it was before. **The tool's own
  sign-in** is listed too when the machine chose an account. An account that needs a sign-in shows the command to run on the machine
  (`agora node account login acct-…`). The list is asked for when the kind is chosen; **Refresh the list**, the icon beside it, asks again, and when the machine
  cannot list them the start keeps the machine's choice. The choice is signed with the start (`directory-action-v5`), so the hub can
  neither change nor drop it. Screens: `screens/start-account-{dark,light}.png`, `screens/start-account-needs-login-{dark,light}.png`.

Choose an online **Machine**, a known **Project** or another **Working folder** on that machine, then **Use this folder**.
The canonical folder is shown before choosing an agent and starting it. Default launch uses exactly this folder; it does not
create a branch or working copy. A Git folder offers **Create an isolated working copy** as an unchecked option. Non-Git
folders offer terminals/chat and files without Git history or diffs. Newly selected folders appear without restarting the machine.

**Create a shared project ID** explicitly writes `.agent-project.json`. Explain that committing/copying this file groups copies
on other machines; it does not sync source files. A changed previously confirmed ID requires an explicit association checkbox.
The project filter groups the same identity across machines, retaining each machine/path and its sessions. Several agents in
one folder display **Shared folder**. If a machine lacks directory support, show an update message and keep the form open.
Directory actions require a browser device trusted on the machine; the node verifies its exact signed selection.

## Addresses and machine identity

Machine host names are display labels; enrollment IDs remain the identity used for navigation, project-machine counts and
online status. Two machines with the same host name stay separate. Their IDs appear beside the name and in the launch selector
and machine details. A project shared by two enrolled IDs counts as two machines even when both host names match.

An agent's hub-qualified **Agent address** (`<node>/<agent>`) is copied from its pane's ⋯ (**Copy agent address**, t-4239); the
agent's full-size view shows it with an explicit copy action. Nothing in an agent pane draws below its lower edge; a menu from its header may reach over
the pane beside it, and the terminal settings scroll inside themselves in a short pane.
Copy the actual routing identifier, never construct it from the host name. The address remains selectable when clipboard access
is unavailable and the UI explains manual copying (from ⋯, in the Copy refused notice). Demo tiles without an enrolled identity offer no fictitious address.

### Clipboard across devices

In a secure, connected window, open **Clipboard** from the command palette. Enable it on each device, then
match the code on the second device with the code offered by an enabled device. Before sharing in the
opposite direction, verify the first device's code on the second one too.

Use **Add copied text**. If the window cannot read your clipboard, paste into the field and use **Add to clipboard**. Items last
15 minutes. Open an item on another approved device to copy it there. To paste into an agent instead,
focus its terminal or draft before opening the command palette (Ctrl+Shift+K from a terminal), then use **Paste here**. A draft stays
unsent, and terminals use the same confirmation as ordinary paste. Use **Clear clipboard** to remove
the shared items.

After enabling Clipboard on this device, use **Copy to your devices** on a Last Reply preview or a terminal's Copy offer.
Review the offered text in Clipboard and confirm with **Add to clipboard**. The selected agent's name travels encrypted with
the preview. **Copy** in the original offer still copies to this device.

Machines' fleet Jobs and Updates pages, their addresses and the retained action owners are described in
[Machines: Jobs and Updates](machines-fleet-pages.md).
