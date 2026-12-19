# The window's places and pages: an audit (2026-12-19)

The maintainer, 2026-12-19: "we must gather the content and the UI into one complete system; ours is a tangle". This is part (1)
of t-11020 (with t-11008, the Board place, and t-11014, Machines). It lists what the window and the phone have today, where one thing
shows up in several places, where a click leads away from the window, and where one thing has two names. The target comes next, as a
Proposed ADR amending [ADR-0024](../adr/0024-simplicity-and-visual-quality.md)'s places, then sheets.

**How it was read.** The demo window (`#/demo?demo-flow`) at 1440×900 and the phone at 390×844, dark, English, driven by a script
that opens every place, its first item, its views, the right sidebar's tabs, the top bar's menus, the palette, every Settings section
and the pages outside the shell, then reading the code (`apps/web/src/App.tsx`, `shell/places.tsx`, `components/rail.ts`,
`layout/panels.ts`, `phone/nav.ts`). What only a live hub shows (a project's Team, GitHub and Board settings; Settings' Sign-in,
Devices, Agents and Shared with agents) was read in the code and in the screens under `docs/ux/screens/`. The desktop app's own
chrome is agent-14's part, read from its source (below).

## 1. What there is

### The window (the shell)

The icon bar has **11 entries**: Home, Needs you, Agents, Board, Team chat, Changes, Usage, Machines, Office, and at its foot Health
and Settings. Each place has a second area (a list) and a main area. Around them: the top bar (where you are, Search or run a
command, **Tools**, the theme button, **⋯**, the right sidebar's switch), the **right sidebar** with 6 tabs (5 when no plan has reported), and the status bar.

| Place | Second area | Main area | Inside it |
| --- | --- | --- | --- |
| Home | Projects (each with its agents and machines), Machines | The request on top, then agents by state (Working, Finished or failed, Stopped or idle) | — |
| Needs you | The requests, one row each | The chosen request | — |
| Agents | Start an agent, filter, group by Machine / Project / Agent / State, Add a project | Panes in tabs and tiles | 15 pane kinds (below) |
| Board | Projects with "N tasks · M doing", All projects, Quiet projects, **Show** (filters) | Project title, a strip of views, the columns | Tasks, Team, Flow, Workspaces; GitHub and Board settings in the strip's More |
| Team chat | All / To me / From me / Needs a reply / Activity, Channels ("Everyone in …"), Direct | The mailbox, a message, the Everyone room | — |
| Changes | All projects, each project | Changed folders and their files | — |
| Usage | All plans, Plans (per machine), Projects (tokens) | Plans' meters and resets | — |
| Machines | All machines, each machine | A card per machine (health, open projects, agents), **Manage** | Manage leaves the shell (below) |
| Office | — (Health's list when Health is pressed) | Map or 3D Office | Time, labels, camera, tour |
| Health (icon bar foot, when there are machines) | Machines by health: Needs a look, Fine, Offline; Open Machines | Unchanged: the place under it stays | It is not a place: it lays a health list over the current place's second area until the place changes |
| Settings | This window (Appearance, Notifications, Terminal, Keyboard), Agents (Agents, Helpers, Shared with agents, Plugins), Security (Sign-in, Devices), About and updates, Advanced | The section | 12 sections |

**The right sidebar** (beside every place): Needs you, Changes, Projects, Team chat, Clipboard, Usage.

**Tools** (top bar): Open the terminal / Changes / Files / the File manager beside, then Needs you, Projects, Team chat, Usage, Map
as panes. **⋯** holds Preview and Layout. The palette (Ctrl K) starts with "Next that needs me", Go to Home, Show my machines,
Settings, "Go to tab N", "Side panel: …" ×6, then one Open, Copy last reply and Start per agent or project.

**Pane kinds** in Agents' tiles: Fleet, Needs you, Projects, Team chat, Usage, Preview, Map, Theme (global); Terminal, Changes, Files,
File manager (tools of an agent); Agent, Conversation; Empty pane.

### Pages outside the shell

These replace the whole window: no icon bar, their own top line and a Back. (`#/device/…` and `#/settings/…` are Settings: inside the shell they open the
Settings place; only the phone and the old frame draw them as a page, and the Settings place still links out to `#/device/<section>`
for a section its host cannot draw.)

Four dialogs fill the window like pages, with their own header and Close but no address or Back: Files, a diff, History and
Clipboard.

| Route | Page | Back goes to |
| --- | --- | --- |
| `#/machines` | Machines (Your Agora, every machine card) | Home (the phone: More) |
| `#/machines/<id>` | One machine, "Manage": Flow permission, Machine settings, Maintenance, Permissions, Agent updates, Resources and agents | "All machines" (`#/machines`) |
| `#/agent/<id>` | One agent, full window (Focus); notifications and links in messages open it | Home (read in `App.tsx`; the survey's id was not a demo agent) |
| `#/catalog`, `#/catalog/plugins` | Themes and plugins gallery, opened from Settings → Appearance, the plugins dialog and the palette | Home |
| `#/audit` | Hub audit log | Home |
| `#/gallery`, `#/gallery/settings…`, `#/gallery/github` | The component gallery and its demo pages (also when signed out) | — |

### A second frame, hidden

The window still carries the frame it had before the shell (agent list, right rail and panels, `.ide`). Nothing in the window switches
to it: only `agora.shell=off` in the browser's storage does (`shell/nav.ts`). It is a second navigation system kept alive in the code
and in tests that ask for it.

### The phone

Bottom bar: Home, Needs you, Agents, Board, **More**. More lists Team chat, Changes, Clipboard, Usage, Machines, Office, Settings,
Start an agent, Preview and, with a hub, Lock now, each a screen of its own with a Back; an agent opens full screen. Its own addresses:
`#/needs`, `#/agents`, `#/board`, `#/more`, `#/messages`, `#/changes`, `#/clipboard`, `#/usage`, `#/office`, `#/preview`, `#/theme`,
`#/approvals/<id>`.

![Home: the request on top, agents by state, projects and machines on the left, the right sidebar folded to its icons](2026-12-19-window-ia-audit/home-1440-dark.png)
![The phone's More: nine rows (ten with Lock now), each a screen](2026-12-19-window-ia-audit/phone-more-390-dark.png)

### The desktop app

Read from the app's source at 97e38f38b by agent-14 (screens follow). Everything inside the window is the hub's page as above; the app
adds three screens of its own and the system's chrome:

- **Connect to a hub** (first start, after Forget, or when the saved hub fails): hub address, CA certificate, fingerprints, Connect.
  It has its own word list and its own light and dark (not the window's tokens, themes or Fluent files), names CLI commands
  (`agora hub fingerprint`), and has no Back or Cancel.
- **Flow permission**, the one second window: reached only from Machines → Manage → Flow permission, on the machine that runs the
  app; the same setting is `agora node flow` and shows as the machine's permission.
- **Start errors**: two system dialogs with OK only.
- **Menus**: on macOS the app menu (About, Settings… ⌘,), File (Close Pane ⌘W, Reopen Closed Tab ⇧⌘T, Close Window ⇧⌘W), Edit,
  View (zoom), Window, and Help with one item, Open in Safe Mode. Windows has Safe Mode in the system menu and Linux in a title bar
  button, so one command lives in three places by system. Zoom, Settings, Close Pane and Reopen also exist in the page.
- **Frame**: macOS draws its window buttons in the window's top bar; Windows draws them in the page after a moment and falls back to
  the system bar on some screens, so the frame changes from screen to screen; Linux keeps the system bar.
- **No tray icon and no Dock badge**: a waiting request shows only in the page title (hidden on macOS). Closing the window hides it.
- **About twice** (the system's About panel and Settings → About), and updating is a link to the release page.

## 2. One thing, several places

| Thing | Where it shows today | Count |
| --- | --- | --- |
| A request that needs you | Needs you place; its icon bar count; Home's top card; the right sidebar's first tab; the status bar ("1 needs you"); Tools → Needs you as a pane; the palette's "Next that needs me"; on a page outside the shell a floating "1 thing needs you" and a dialog over the page; the phone's tab | 9 |
| The list of projects | Home's second area; Agents grouped by project (and its project picker); Board's second area; Changes' second area; Usage's Projects group; the right sidebar's Projects tab; Tools → Projects as a pane; the phone's Board | 8 |
| The machines | Home's second area; Machines place; `#/machines` page; a machine's page; Health's list in Office; the Office map; Usage's Plans (one per machine); the status bar ("2 of 3 machines online"); the phone's Machines | 9 |
| Team chat | Its place; the right sidebar tab; Tools → Team chat as a pane; the status bar ("2 unread"); the phone's More | 5 |
| Changes | Its place; the right sidebar tab; "Open Changes beside" (an agent's tool); an agent pane's Changes view; the phone's More | 5 |
| Usage | Its place; the right sidebar tab; Tools → Usage as a pane; the status bar's limit warning; the Agents list's meters; the phone's More | 6 |
| The map | Office place (Map / 3D Office); Tools → Map as a pane; the phone's Office | 3 |
| About and updates | Settings → About and updates; the desktop app's About panel; the release toast | 3 |
| Safe Mode, zoom, close a pane | The page's keys and palette; the desktop app's menus (macOS), system menu (Windows), title bar button (Linux) | 2–3 |
| Start an agent | Agents' header; the agent list's + and each machine's +; a pane's +; the palette (agent, project); the phone's Agents header and More | 6 |
| Lock | The top bar; the palette (command and extra); the phone's More | 3 |
| Clipboard | The right sidebar; the phone's More; the palette; its dialog | 4 |
| Settings | The icon bar's foot; the palette; the phone's More; the old `#/device` and `#/settings` pages | 4 |
| Tools (open a pane beside) | The top bar's Tools; each pane's and tab's +; a pane's menu (swap) | 3 |
| Settings of one thing | A project's: Board settings, in the Board strip's More. A machine's: on its page outside the shell ("Machine settings", "Maintenance", "Permissions", "Flow permission"), whose "Agent settings" opens global Settings → Agents. A machine's default sign-ins: in Usage (window, phone and side tab). Look: Settings → Appearance, the theme button in the top bar, the theme editor pane, the phone's `#/theme`, More's "Choose theme", the `#/catalog` gallery. Plugins: Settings → Plugins and `#/catalog/plugins` | — |

On Home at 1440 one request is shown three times at once: the icon bar's count, the top card and the status bar (the right sidebar
leaves out what the main area shows, since t-4267). The Needs you place's list also holds agents that wait without a request.

![The right sidebar's Projects tab beside Home's own Projects list](2026-12-19-window-ia-audit/sidebar-projects-1440-dark.png)
![Tools: four of an agent's tools, then five places again as panes](2026-12-19-window-ia-audit/tools-menu-1440-dark.png)

## 3. Detours and dead ends

1. **A machine's Manage leaves the window.** Machines → Manage opens `#/machines/<id>`: the icon bar goes, an older top line comes
   (with its own theme, map, settings and layout buttons), a waiting request becomes a dialog over the page, and Back leads to
   another page of all machines (`#/machines`), whose Back leads Home, not to the Machines place. Its "Agent settings" leaves again,
   to global Settings.
2. **Health is a button that is half a place.** It lays a health list over the current place's second area, with "Open Machines" at
   its foot, and it closes when the place changes: machine health lives in Machines, a machine's page and this list.
3. **Board's views are hard to see.** The strip under the title is 13 px muted text in a segmented control, read as a filter; GitHub
   and Board settings sit in its More. Team, Flow and Workspaces had been at the bottom of the second area before (t-10507) and moved
   here; the second area still ends with the board's filters (Show), so navigation and filters share one column.
4. **The right sidebar crowds the main area.** At 1440 with it open, Board's third column (Review) is cut off; on Home it repeats
   the request already on top.
5. **An agent's link leaves the window.** `#/agent/<id>` (a notification, a link in a message) opens the Focus page without the icon
   bar; the shell's own way is the Agents place.
6. **Two ways to open the same view as a pane or a place.** Needs you, Projects, Team chat, Usage and Map exist as places (or tabs)
   and as panes (Tools); the person must know which is which.
7. **The phone's More is a second menu of places**, nine or ten rows deep, with Settings and Start among them.
8. **The desktop app's Connect screen and Flow permission window** have no way back and speak in words of their own (above).
9. **Counts disagree between screens.** In the same demo the status bar and More say "2 of 3 machines online" and Home counts
   7 agents, while the phone's Machines page says "2 of 2 machines online, 5 agents running"; Home lists Laptop with 4 agents and
   Laptop's own page lists 5. Each screen counts with its own rule (online only, running only, closed ones or not).

![Board: the project's views as a faint strip; Show (filters) at the foot of the projects list](2026-12-19-window-ia-audit/board-1440-dark.png)
![A machine's Manage: a page outside the window with its own top line](2026-12-19-window-ia-audit/machine-page-1440-dark.png)
![Health: Office with the machines' health in its list](2026-12-19-window-ia-audit/health-1440-dark.png)

## 4. One thing, two names

| Thing | Names today (en) | Names today (tr) |
| --- | --- | --- |
| The place of a project's tasks, flow and team | Board (icon bar, crumb, phone tab) · Projects (right sidebar, Tools, a pane, Board's own list) | Pano · Projeler |
| A project's settings | Board settings | Pano ayarları |
| Home as a pane | Fleet | Genel durum (a third meaning) |
| The map | Office (place) · Map (Tools, pane, Office's own switch) · Live Office (its title) | Ofis · Harita · Canlı Ofis |
| The hub's machine | Your Agora (`#/machines`) · Hub (badge) | Agora'nız · Hub |
| Machine health | Health (icon bar) · Machine health (its name) · Resources and agents (a machine's page) | Sağlık · Makine sağlığı · Kaynaklar ve ajanlar |
| A machine's own page | Manage (button) · Machine settings (one of its sections) | Yönet · Makine ayarları |
| Needs you, short | Needs you · Needs you | Sizi bekleyenler · Bekleyen |

## 5. The map

```mermaid
flowchart LR
  subgraph Shell[The window: icon bar]
    Home --> Needs[Needs you]
    Agents
    Board -->|views strip| Tasks & Team & Flow & Workspaces
    Board -->|"strip's More"| GitHub & BoardSettings["Board settings"]
    Chat[Team chat]
    Changes
    Usage
    Machines
    Office
    Health -.->|"lays its list over"| Machines
    Settings
  end
  RS["Right sidebar: Needs you · Changes · Projects · Team chat · Clipboard · Usage"] -.duplicates.-> Needs & Changes & Board & Chat & Usage
  Tools["Tools menu: panes"] -.duplicates.-> Needs & Board & Chat & Usage & Office
  Machines -->|Manage| MP["#/machines/id (outside the shell)"]
  MP -->|All machines| MS["#/machines (outside the shell)"]
  MS -->|Back| Home
  MP -->|Agent settings| Settings
  Link["Notification or link"] --> Focus["#/agent/id (outside the shell)"]
  Settings -.-> Catalog["#/catalog (outside the shell)"]
```

## 6. What this asks of the target

- **Fewer places, each owning its things.** Today 11 icon bar entries, 6 right sidebar tabs, 5 Tools panes and 6 pages outside the
  shell reach about 9 subjects. Each subject should have one home; other surfaces may point to it (a count, a link) but not repeat it.
- **One pattern everywhere: a list, then the chosen item's detail beside it, on the same screen.** Projects and Machines are the two
  places that break it most (a faint strip of views; a page outside the window).
- **A thing's settings live with the thing.** A project's in the project, a machine's in the machine; global Settings only for the
  person, this window and the hub.
- **Attention first.** "Needs you" is one queue, reached from everywhere, shown once per screen.
- **One word per thing**, in both languages (the tables above).

## 7. Screen walks by the other agents

The leader split the walk: agent-258 took Home, Needs you and Agents; agent-1 took Team chat, Changes, Usage and Office; agent-12 took
Settings, the right sidebar and the palette; agent-62 took the phone; agent-14 took the desktop app. agent-1 used a scratch hub with fake
agents and the others used the demo. Their screenshots stay on their machines. These are the findings sections 1–4 did not already
have.

**Home, Needs you, Agents** (agent-258)

- A project row on Home goes to the Board, not to its agents. Its ⋯ menu offers Pin, Colour and Remove, but no Start.
- Home's state groups put a waiting agent under Working: 4 in that group, while the status bar says 3 working.
- Review on Home's request opens Agents with the request inline. In the Needs you place the same request opens in place and switches the
  right sidebar to Changes.
- Choosing an agent row that is already open can close its tab instead of focusing it.
- Starting an agent takes 5 clicks with Laptop and login-fix chosen in advance: Agents, Start an agent, Use this folder, the kind, Start.
- Three Turkish forms for one state: "Sizi bekleyenler" (the queue), "Bekleyen" (short), "Sizi bekliyor" (an agent's state).
- One name, two meanings: Review is the request's button and also the board's column.
- Conversation is "Konuşma" in an agent's pane and "Sohbet" elsewhere. Preview is "Önizle" and "Önizleme".

**Team chat** (agent-1)

- The list mixes three kinds of row that look the same: five filters (All messages, To me, From me, Needs a reply, Activity), rooms,
  and direct talks.
- One idea has three names: "Everyone" (the page that writes to all), "Everyone in <project>" (the room) and "#project" (the channel
  shown raw).
- Activity is both a row and a "Show activity" switch. Its empty text also shows on From me, where it is wrong.
- Mark all read sits on views where it does nothing.
- The reading pane's composer writes to the message's sender, not to the open room.
- Direct rows carry two agent names and wrap to three lines in the 288 px list.

**Changes** (agent-1)

- One list, two kinds of title: a shared folder is titled by the project, an agent's own worktree by the agent.
- The full local path is the card's main text, longer than its title.
- Show files lists only names. The diff is behind an icon that leaves for the Agents place, and it may open a different agent of the
  project than the card's.
- The count means agents with changes, while the list says files.

**Usage** (agent-1)

- The list changes kind with the data: plans per machine in the demo, only projects in an empty hub.
- One fact, two words: "Account info unavailable" in the window, "Sign-in status unknown" on the phone.
- "Limit 97 %" reads as a cap of 97 %, but it means 97 % used.
- Nothing in Usage acts on a plan; it only reports.
- "Am I near a limit" has three entries: the place, the side tab and the status bar chip.

**Office** (agent-1)

- Its two tabs are "Map | 3D Office" in the window and "Office | Map" on the phone, under a page titled Office.
- The 3D view has its own words: building for machine, floor for project, desk for agent, and "On a break" for Idle. One of its panel
  tabs is called Places, the name the window uses for its icon bar items.
- Its panel lists Needs you, recent messages and board progress again.
- It has seven controls on the canvas, three of them camera presets.
- A request shows in five places on this screen.

**Settings, right sidebar, palette** (agent-12)

- Neither Settings' search nor the palette finds "account" or "hesap": accounts live in Usage, are chosen in Start, and plan limits
  sit in a project's menu.
- "update" finds only About and updates, though updates happen on a machine's page. On the phone it finds nothing.
- "flow" finds only Settings › Flows, which opens the Board's Tasks rather than Flow. On the phone the palette finds nothing.
- **A dead end on the phone.** Settings › Flows › "Open Board" writes `#/device/flows` and shows a blank page with no title and no
  Back. The settings screens return nothing for a Board entry, because the redirect handles only Machines.
- Appearance's "Choose a design" opens agent card designs, a gallery other than the theme gallery. It is also reachable from Agents'
  toolbar, an agent's menu and the palette.
- Lock is in the top bar, the phone's More and the palette. Device trust approvals are also in Needs you.
- The side tabs' keys (Alt+Shift+1…6) shift when Needs you is left out.

**The phone** (agent-62; 390 in both themes, 320 dark, Turkish 390; 44 screens, every control's name and size)

- **Back always goes Home from an agent.** Agents → agent → Back lands on Home, and so does More → Changes → row → Back. The phone has
  seven Back labels: "Back to the list" (it means Home), "Back to More", "Back to Team chat", "Back to messages", "All machines",
  "Back" and "Close".
- **Two frames.** Machines and Settings are the window's pages: no bottom bar, no Search, their own top bar. Every screen under More
  drops the bar too, and with it the Needs-you count.
- **Setting up a flow is impossible** on a phone: Board › Flow says "use a wider window". Its first step says "To do" while the column
  is called Backlog.
- **Two Mores** on the Board: the views row's overflow and the bar's More ("Diğer" both).
- Home and Agents list the same agents twice, by machine and by project; Agents' rows show the state as an icon only.
- A Changes row opens the agent's screen, not the diff.
- Search opens a screen titled "Command palette". The phone shows keyboard words ("Click one to paste", Ctrl F, Settings › Keyboard).
  Clipboard is "Kopyalar".
- Small faults:
  - at 320 the terminal key bar cuts Paste to "P";
  - at 390 the Machines intro wraps one word per line beside "Update machines…";
  - unnamed controls: 9 agent links on Machines, Clipboard's switch, Preview's manual form, the theme editor's 51 hex fields;
  - the t-N copy button is 22 px wide.
- Taps from Home: approve 2, start 4, give 4 + Done, accept 4, see changes 2, a machine setting 4 (most are commands to run on the
  machine), update all 4, preview 3, answer Team chat 6 plus typing, set up a flow: not possible.

**The desktop app on Windows** (agent-153; read from the source at cab9bbb88, no fresh screens: the build was refused by the machine's
guard and the installed app would have opened the person's own hub)

- No menu bar: Close Pane, Reopen Closed Tab, Close Window and Settings have no menu and no Ctrl shortcut. Zoom is Ctrl+=, Ctrl+- and
  Ctrl+0, but only while no terminal has the keyboard.
- Closing the window quits the app, while on macOS it hides it: with no tray icon there is nothing to keep it running.
- The frame changes by screen: sign-in, `#/demo` and safe mode keep the system title bar, the shell draws its own.
- When the saved loopback port is busy, the app uses another port for that run, and the hub asks for a new sign-in with no word why.
- The page's own maximize button opens no Snap layouts; Win+Z and edge snapping still work.
- A notification's click works only while the toast is on screen, not from the Action Center.
- The installer is unsigned, so SmartScreen warns before it runs.
- The Flow permission window has its own colours and words, and opens only when the app, a live node with the same hub and the
  `agora` command are all on that machine.

**Jobs, as the walks counted them.** Approve a request takes 2 everywhere. Give a task takes 4 from a project row on Home: the project,
Give to an agent, the agent, Give the task. Accept a report takes 3: the project, Read report, Accept. Reply in Team chat takes 2 plus
the text. A machine's page takes 1 from Home's machine link or 2 through Machines › Manage. A preview takes 3 from a Home tile. Where they differ
from the first counts in Amendment C's table of ten jobs, these are the measured ones.

Screens: `2026-12-19-window-ia-audit/` (dark, 1440 and 390; demo data). The desktop app's screens follow from agent-14; Windows has
none yet (see agent-153's note above).
