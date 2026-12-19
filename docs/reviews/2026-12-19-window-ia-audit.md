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
command, **Tools**, the theme button, **⋯**, the right sidebar's switch), the **right sidebar** with 6 tabs, and the status bar.

| Place | Second area | Main area | Inside it |
| --- | --- | --- | --- |
| Home | Projects (each with its agents and machines), Machines | The request on top, then agents by state (Working, Finished or failed, Stopped or idle) | — |
| Needs you | The requests, one row each | The chosen request | — |
| Agents | Start an agent, filter, group by Machine / Project / Agent / State, Add a project | Panes in tabs and tiles | 14 pane kinds (below) |
| Board | Projects with "N tasks · M doing", All projects, Quiet projects, **Show** (filters) | Project title, a strip of views, the columns | Tasks, Team, Flow, Workspaces; GitHub and Board settings in the strip's More |
| Team chat | All / To me / From me / Needs a reply / Activity, Channels ("Everyone in …"), Direct | The mailbox, a message, the Everyone room | — |
| Changes | All projects, each project | Changed folders and their files | — |
| Usage | All plans, Plans (per machine), Projects (tokens) | Plans' meters and resets | — |
| Machines | All machines, each machine | A card per machine (health, open projects, agents), **Manage** | Manage leaves the shell (below) |
| Office | — (Health's list when Health is pressed) | Map or 3D Office | Time, labels, camera, tour |
| Health (icon bar foot) | Machines by health: Needs a look, Fine, Offline; Open Machines | The Office | It is not a place: it opens Office with its list |
| Settings | This window (Appearance, Notifications, Terminal, Keyboard), Agents (Agents, Helpers, Shared with agents, Plugins), Security (Sign-in, Devices), About and updates, Advanced | The section | 12 sections |

**The right sidebar** (beside every place): Needs you, Changes, Projects, Team chat, Clipboard, Usage.

**Tools** (top bar): Open the terminal / Changes / Files / the File manager beside, then Needs you, Projects, Team chat, Usage, Map
as panes. **⋯** holds Preview and Layout. The palette (Ctrl K) starts with "Next that needs me", Go to Home, Show my machines,
Settings, "Go to tab N", "Side panel: …" ×6, then one Open, Copy last reply and Start per agent or project.

**Pane kinds** in Agents' tiles: Fleet, Needs you, Projects, Team chat, Usage, Preview, Map, Theme (global); Terminal, Changes, Files,
File manager (tools of an agent); Agent, Conversation; Empty pane.

### Pages outside the shell

These replace the whole window: no icon bar, their own top line and a Back. (`#/device/…` is Settings: inside the shell it opens the
Settings place; only the phone and the old frame draw it as a page.)

| Route | Page | Back goes to |
| --- | --- | --- |
| `#/machines` | Machines (Your Agora, every machine card) | Home |
| `#/machines/<id>` | One machine, "Manage": Flow permission, Machine settings, Maintenance, Permissions, Resources and agents | "All machines" (`#/machines`) |
| `#/agent/<id>` | One agent, full window (Focus); notifications and links in messages open it | Home (read in `App.tsx`; the survey's id was not a demo agent) |
| `#/catalog`, `#/catalog/plugins` | Themes and plugins gallery, opened from Settings → Appearance, the plugins dialog and the palette | Home |
| `#/audit` | Hub audit log | Home |

### A second frame, hidden

The window still carries the frame it had before the shell (agent list, right rail and panels, `.ide`). Nothing in the window switches
to it: only `agora.shell=off` in the browser's storage does (`shell/nav.ts`). It is a second navigation system kept alive in the code
and in tests that ask for it.

### The phone

Bottom bar: Home, Needs you, Agents, Board, **More**. More lists Team chat, Changes, Clipboard, Usage, Machines, Office, Settings,
Start an agent, Preview, each a screen of its own with a Back; an agent opens full screen.

![Home: the request on top, agents by state, projects and machines on the left, the right sidebar folded to its icons](2026-12-19-window-ia-audit/home-1440-dark.png)
![The phone's More: nine rows, each a screen](2026-12-19-window-ia-audit/phone-more-390-dark.png)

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
| The map | Office place (Map / 3D Office); Tools → Map as a pane; Health opens it; the phone's Office | 4 |
| About and updates | Settings → About and updates; the desktop app's About panel; the release toast | 3 |
| Safe Mode, zoom, close a pane | The page's keys and palette; the desktop app's menus (macOS), system menu (Windows), title bar button (Linux) | 2–3 |
| Settings of one thing | A project's: Board settings, in the Board strip's More. A machine's: on its page outside the shell ("Machine settings", "Maintenance", "Permissions", "Flow permission"), whose "Agent settings" opens global Settings → Agents. Look: Settings → Appearance, the theme button in the top bar, the theme editor pane, the `#/catalog` gallery. Plugins: Settings → Plugins and `#/catalog/plugins` | — |

On Home at 1440 one request is shown four times at once: the icon bar's count, the top card, the right sidebar and the status bar.

![The right sidebar's Projects tab beside Home's own Projects list](2026-12-19-window-ia-audit/sidebar-projects-1440-dark.png)
![Tools: four of an agent's tools, then five places again as panes](2026-12-19-window-ia-audit/tools-menu-1440-dark.png)

## 3. Detours and dead ends

1. **A machine's Manage leaves the window.** Machines → Manage opens `#/machines/<id>`: the icon bar goes, an older top line comes
   (with its own theme, map, settings and layout buttons), a waiting request becomes a dialog over the page, and Back leads to
   another page of all machines (`#/machines`), whose Back leads Home, not to the Machines place. Its "Agent settings" leaves again,
   to global Settings.
2. **Health is a button that changes place.** It opens Office with a health list in Office's second area and "Open Machines" at the
   foot: machine health lives in Machines, Office and Health.
3. **Board's views are hard to see.** The strip under the title is 13 px muted text in a segmented control, read as a filter; GitHub
   and Board settings sit in its More. Team, Flow and Workspaces had been at the bottom of the second area before (t-10507) and moved
   here; the second area still ends with the board's filters (Show), so navigation and filters share one column.
4. **The right sidebar crowds the main area.** At 1440 with it open, Board's third column (Review) is cut off; on Home it repeats
   the request already on top.
5. **An agent's link leaves the window.** `#/agent/<id>` (a notification, a link in a message) opens the Focus page without the icon
   bar; the shell's own way is the Agents place.
6. **Two ways to open the same view as a pane or a place.** Needs you, Projects, Team chat, Usage and Map exist as places (or tabs)
   and as panes (Tools); the person must know which is which.
7. **The phone's More is a second menu of places**, nine rows deep, with Settings and Start among them.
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
    Health -.->|opens| Office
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

Screens: `2026-12-19-window-ia-audit/` (dark, 1440 and 390; demo data). The desktop app's screens follow from agent-14.
