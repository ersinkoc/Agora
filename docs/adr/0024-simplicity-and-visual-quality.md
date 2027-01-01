# 0024. Simplicity and visual quality are requirements
Status: Accepted
Date: 2026-11-07

## Context
The product must be visually striking and must never feel complicated, even though it manages many machines,
projects, agents, and clients. Without explicit rules, every feature adds a panel, a setting, and a term.

## Decision
- Progressive disclosure in three layers (Glance, Focus, Deep) as defined in `ux/visual-language.md`.
- A user-facing vocabulary separate from engineering terms; internal terms never appear in the UI.
- A complexity budget (one primary action per screen, two side panels, two navigation levels, justified settings).
- A token-based design system shared by web, desktop, and TUI, with a component gallery and visual regression tests.
- Measurable goals: time to first agent ≤ 60 s, first-glance test ≤ 5 s, usability sessions per phase.

## Consequences
- Features that cannot fit the budget must be redesigned or placed in the Deep layer.
- UI work starts from tokens and components, not from individual screens.
- Brand identity is commissioned from a human designer.

## Amendment A (2026-12-07, t-3703): one shell of places

Status: Accepted (the maintainer, 2026-12-07, through agent-191: "ADR-0024 A evet"). Drafted by agent-199. The build pushes after the
0.3.58 tag, one place per slice.

**Why.** The maintainer (2026-12-07): even an experienced developer spends too long finding where things are, so findability comes
first. The [UI polish audit](../reviews/2026-12-07-ui-polish-audit.md) and agent-192's [navigation
map](../reviews/2026-12-07-ui-navigation-map.md) found a request shown in up to six places at once, Usage and plan limits in two
places under two names, the board three steps away behind an icon, and Settings as one endless page. The maintainer chose the layout:
an icon bar of places, a second area, and a main area ([mockup](../ux/mockups/2026-12-shell/index.html)).

**What changes** (in `ux/visual-language.md` and the window, once accepted):

1. **Glance and the frame.** Today Glance is "Home: attention strip + fleet of agent tiles. Nothing else." Every place now has the
   same frame: an icon bar of places with labels and counts (Home, Needs you, Agents, Board, Team chat, Changes, Usage, Machines,
   Office, and Settings at the foot), a second area whose content depends on the place, and the main area showing what is chosen
   there. Home's main area is still the first request and the agents; the icon bar and the second area sit beside it.
2. **One home for a request.** Today the attention strip lists everything that needs you, and the same request also shows in the right
   rail, the agent list's group, the status line and Home's tile. Now the Needs you place holds the requests (the one that runs out
   first on top); Home shows the first one as a card with "N more in Needs you"; every other surface shows a count or a dot only. The
   phone keeps its dock.
3. **The right rail and the right-side panels go.** What they held becomes places: Needs you, Changes, Board (today's Projects), Team
   chat (today's Messages) and Usage. The icon bar is a bar, not a panel; the second area is the one side area; the main area may
   still split into panes (Agents).
4. **Hub and Standby are visible** (the maintainer's wish). Today the vocabulary hides the hub ("(invisible; 'Your Agora')"). The
   Machines place now gives each machine a role: **Hub** on the machine that runs it (listed first, with its record and its standby's
   state), **Standby** ("takes over if the hub stops"), and **Machine** on the others. "Your Agora" stays the name of the whole; "Hub"
   and "Standby" appear as these role words only, and the glossary and the vocabulary table get them.
5. **Machines is a place.** Today "Machines are a filter, not a level". Machines becomes a place of the icon bar: one row per machine
   with its details and what runs there. Navigation stays two levels (place → machine); elsewhere a machine stays a filter and one of
   the Agents place's groupings.
6. **The header and the status bar** ([spec](../reviews/2026-12-07-settings-regroup.md), sections 3 and 4). The header holds the
   product mark, a breadcrumb (place › choice › item), search and commands, the connection only while it is not live, and Lock. The
   status bar shows live facts only, each opening its place, and no count the icon bar shows. "N agents" and "N need you" leave it.
   [ADR-0114](0114-community-plugins-run-sandboxed-and-ask-for-what-they-see.md) C3 names them among the window's own items; its rule
   is unchanged: the window's items come first, and the plugin segments (at most three) are cut first.

**What it keeps:**

- Glance, Focus and Deep: the icon bar and Home are Glance, a place's main area is Focus, and Settings sections and dialogs are Deep.
- Two levels of navigation (place → item) and one primary action per screen.
- At most two side areas, the UI vocabulary (with the two role words added), the token design system and one kit, and the measurable
  goals. The first-glance test now reads the Needs you count and Home's card.
- "Every setting must justify itself". Settings becomes short sections, and two settings go because their defaults work
  ([regroup](../reviews/2026-12-07-settings-regroup.md), approved by agent-191).

**Decided with it** (agent-191, 2026-12-07, on the maintainer's "use SVG, animation and icon sets"):

- One line icon set, Lucide (ISC), vendored as path data for the icons used.
- Motion tokens (120, 200 and 320 ms, one standard and one emphasis easing), used only with a purpose, and off under reduced motion.
  Never in the terminal or a hot path, and nothing delays input ([ADR-0022](0022-performance-budgets.md)).
- Theme-aware SVG illustrations for the empty, first-run and offline states.

**Consequences once accepted:**

- `ux/visual-language.md` changes its Glance row, the Hub row of the vocabulary, and the budget's side-panel and machines lines.
- `ux/main-window.md` describes the shell, the visual baselines move, and the old `#/device/<section>` addresses keep landing.
- The phone keeps its bottom bar: Home, Needs you, Agents, Board, More.
- Build order, after the tag, one place per slice: the shell, the icon swap and the motion tokens (agent-192), then Usage and Settings
  (agent-199), Machines and the other pages and dialogs (agent-197).

## Amendment B (2026-12-17, t-10263): one visual language, calmer surfaces and purposeful motion

Status: Accepted (the maintainer, 2026-12-17: "onaylıyorum devam et", on the direction canvas with decisions K1–K6). Drafted by
agent-272. Mockup shots: [mockups/2026-12-makeover](../ux/mockups/2026-12-makeover/README.md).

**Why.** The maintainer finds the whole window rough and inconsistent, and asked for the visual polish and motion other agent
workspaces have. The audit of 2026-12-17 found the causes in the system, not in single screens:

- **No UI font is shipped.** The tokens name Inter Variable, but no `@font-face` and no font file is in the web bundle, so the window
  falls back to the system font and looks different on every OS (Noto Sans on Linux, Segoe UI on Windows, SF on macOS).
- **Boxes in boxes.** Surfaces are plain neutrals with no relation to the accent, so separation is done with solid borders: a group card
  holds row cards, a board column box holds card boxes, a settings box holds ruled rows.
- **A coloured state pill on every tile.** On Home all ten tiles carry one, so the agent that needs the person does not stand out.
- **Motion has no shared vocabulary.** Two token sets (`--motion-*`, `--duration-*`), 43 hard-coded Tailwind `duration-*` classes
  against 12 uses of a token, and no shared press, enter, selection or arrival motion.

**Decisions.**

1. **The window ships its font (K1).** Inter Variable (SIL OFL 1.1), roman, Latin and Latin Extended subsets, as woff2 in the web
   bundle; no network fetch. The monospace stack and the terminal's own font settings do not change. The bundle budgets in
   `docs/design/performance.md` rise by the font's size in the commit that adds it.
2. **Neutrals lean toward the accent; borders become hairlines (K3).** Dark and Light take a surface ramp tinted toward the accent's
   hue (dark `#0b0b10`, `#13131b`, `#1a1a24`, border `#242432`; light `#f6f6f9`, `#ffffff`, `#f0f0f5`, border `#e1e1ea`, 1.2:1 on
   its surface as the terminal client's pane lines need; the raised surface stays derived from them), and borders become faint
   hairlines of that hue (a theme's `border` stays one colour, so a theme file and the contrast table read it as before). No card
   sits inside a card: rows and groups inside a surface separate by tone and spacing.
   High contrast keeps solid borders. The contrast thresholds and their tests do not change.
3. **One motion vocabulary (K2), replacing Amendment A's motion tokens.** Durations 120, 200 and 320 ms and an enter duration of
   420 ms; easings standard `cubic-bezier(.2,0,0,1)`, out `cubic-bezier(.16,1,.3,1)` and spring `cubic-bezier(.34,1.4,.5,1)`, the spring
   only for a press and a selection. Nine named motions: **enter** (an 8 px rise with a fade, staggered 30 ms for at most 8 items),
   **press** (scale .96 and back on the spring), **selection slide** (the chosen mark of the rail, tabs and segmented controls moves to
   its new place), **switch** (the thumb on the spring), **arrival** (a new request rises in once with an amber tint that fades),
   **count tick** (a changed number settles in from above), **finished settle** (the ring fills and the check draws, once),
   **state rings** (below) and **toast** (rises from its corner). Only `transform` and `opacity` animate; the one exception is the
   finished ring's fill and the check's stroke, at most 40 px and once. Colour changes on hover (≤ 120 ms) are not motion. Only today's
   loops stay, one per state that is live: working (its turning arc, or its dot's breathing where no ring is drawn) and needs you (its
   ring's or dot's gentle pulse), and a loading placeholder's slow pulse. Never in the terminal or a hot path, nothing delays input
   (ADR-0022), and everything is still under reduced motion.
4. **State lives on the avatar ring (K4).** The `StateRing` of the pane's head card goes on every agent avatar 24 px or larger (tiles,
   rows, the sidebar's request cards). A filled pill is kept only for **Needs you** and **Failed**; Working, Finished, Idle and Stopped
   show their ring and their coloured word without a fill. Colour + shape + motion + text stays the rule.
5. **The right sidebar starts as its rail when it has nothing new (K5).** It keeps its tabs (t-3974). Only the default changes: on a
   place where it would only say "Nothing else waits" (Home with one request) it starts closed, as its 44 px rail with the counts. A
   person's choice per place (t-4267) always wins; below 1280 px nothing changes.
6. **Home groups its agents by state (K6).** Requests stay cards at the top; the tiles follow under three headings in the UI
   vocabulary: **Working**, **Finished or failed**, **Stopped or idle**. The phone's Home uses the same groups.

**What it keeps.** ADR-0102 whole: one danger red, no stripes, amber only for "needs you" (and the quota sign), and one elevation
(a raised dark surface may carry a 1 px inner top highlight, part of that surface, not a second elevation). The UI vocabulary, the
tokens-only rule, the kit, the complexity budget and Amendment A's shell.

**Consequences.**

- `ux/visual-language.md` changes its state language, typography, radius and depth, and motion lines; `ux/main-window.md` and
  `ux/shell-chrome.md` change with the slices that build Home's groups and the sidebar default.
- Every visual baseline moves; `themes/tokens.ts` stays equal to `tokens.css`; the theme editor's contrast table follows.
- Build order, each slice pushed with shots of both themes at 1440, 1024 and phone width: S1 the font, the ramp, the hairlines and the
  one motion token set; S2 the kit (press, card, row, avatar with its ring, segmented slide, switch, pill dose, the gallery); S3 the
  shell (rail slide, top bar, status bar, sidebar default); S4 one page skeleton (one page header, one filter field, no uppercase
  labels); S5 the places, one per push (Home's groups first); S6 the phone; S7 the desktop shells checked in WebView2 and WebKit.

## Amendment C (2026-12-19, t-11020): six places, one list and its detail, a thing's settings with the thing

Status: Accepted (the maintainer, 2026-12-19, about 11:20, relayed by agent-224: "önerilerine evet": C1 concept A, C2 to C5 as
recommended, the map under Machines). Proposed the same day. Drafted by agent-272 for the maintainer ("we must gather the content and
the UI into one complete system; ours is a tangle"), with t-11008 (the Board place) and t-11014 (Machines). It amends Amendment A's
list of places (item 1), its right sidebar (item 3, as t-3974 brought the sidebar back) and its phone bar, and keeps Amendment B whole.

**Why.** The [window audit](../reviews/2026-12-19-window-ia-audit.md) counted 11 icon bar entries, 6 right sidebar tabs, 5 panes in
Tools and 6 pages outside the shell for about 9 subjects. A request shows in up to 9 places (4 at once on Home), the projects in 8 and
the machines in 9. A machine's Manage leaves the window, Health opens Office, a project's views are a faint strip with its settings
behind More, and Board and Projects, Office and Map, Home and Fleet are each one thing with two names. Counts disagree between screens.
Amendment A gave every subject a place; the places then grew copies (side tabs, panes, pages) instead of each owning its subject.

**Rules.**

1. **At most six places, and each subject has one.** Another surface may show a subject's count or a link to it, never a second copy
   of its list.
2. **One pattern in every place: a list, and the chosen item's detail beside it, in the same window.** The list's first row is the
   place's overview ("All projects", "All machines"); filters are chips above the list, never rows in it; choosing rows shows bulk
   actions. The detail has one header (name, state, the one primary action) and a tab bar of its sections, the overview first and the
   item's **Settings** last. Nothing replaces the window: no page outside the shell.
3. **A thing's settings live with the thing.** A project's in the project, a machine's in the machine, each with an "Applies to" line.
   Global Settings holds only what belongs to the person (this window, sign-in, devices) and to the whole Agora.
4. **Attention first, once per screen.** "Needs you" is one queue. Home leads with it, the right sidebar carries it everywhere else,
   and the icon bar and status bar show only its count.
5. **One address per place, item and section** (`#/projects/<id>/tasks`), so Back, links and notifications land inside the window.
6. **One word per thing**, the same in the window, the phone, the desktop app and the terminal client, and one counting rule per number.

**Ten jobs from Home** (the measure: each in at most 3 clicks, never leaving the window). Today's column is a first count from the
code and the audit's survey, in the desktop window with the shell. The screen walks of the other agents refine it before the decision.

| Job | Today | With concept A |
| --- | --- | --- |
| Approve a request | 2: Review on Home's card, Allow | 1: Allow on Home's queue row |
| Start an agent | 4: Agents, Start an agent, choose, Start | 3: Agents, Start an agent, Start (project and machine from the chosen row) |
| Give a task | 5: Board, the project, the task, Give to an agent, the agent | 3: Projects (the last project open), Give on the task's row, the agent |
| Accept a report | 4: Board, the project, the card in Review, Accept; the Review column is cut off at 1440 with the sidebar open | 2: Home's Review row, Accept |
| See what an agent changed | 3: Agents, the agent, Changes (or the Changes place, the project, the file) | 3: Agents, the agent, Changes; 2 from its row in Home's queue |
| Change one machine's setting | 3, leaving the window: Machines, Manage, the setting; 5 for its agent settings, which leave again to Settings | 3: Machines, the machine, Settings |
| Update all machines | 4, leaving the window twice: Machines, Manage, All machines, Update everything | 2: Machines (All machines open), Update all |
| Open a web preview | 2: ⋯, Preview | 2: the agent's Preview, or ⋯, Preview |
| Answer in Team chat | 3: Team chat, the talk, write | 3: the same |
| Set up a flow | 3 and more: Board, the project, Flow, then its own controls (Settings' Flows only says "Set up per project in Board"); the machine's flow permission sits on its page outside the window | 3: Projects, the project, Flow; the permission is one tab of the machine |

**Concepts.**

- **A. Six places (chosen).** Home, Agents, Projects, Team chat, Machines, Settings. Needs you becomes Home's queue; Changes,
  Board and Usage move into a project's or a machine's sections; Office and Health move into Machines.
- **B. Needs you first.** Needs you replaces Home as the first place, and Home's agents by state move to Agents' overview. It is also
  six places, but the window opens on a list that is empty most of the day.
- **C. Projects hold the agents.** Agents fold into Projects (every agent works in a project): Home, Projects, Team chat, Machines,
  Settings. It has five places, but an agent's panes across projects, today's main work surface, lose their place.

**Concept A in detail.**

| Place (en / tr) | List | Detail of the chosen item: its tabs |
| --- | --- | --- |
| Home / Ana sayfa | Needs you (requests, the one that runs out first on top), Review (tasks waiting for the person), Unread to me, Overview | A request with its actions; Overview is today's Home: agents by state |
| Agents / Ajanlar | Today's list (grouped by machine, project, agent or state), Start an agent on top | The panes (terminal, conversation, files, changes, preview); one agent full size is a pane maximised, not a page |
| Projects / Projeler | All projects, then each project; Quiet projects at the foot | Overview (Needs you and Review first, then working agents, tasks, changes, tokens), Tasks (the columns), Flow, Team, Workspaces, Changes, GitHub, Settings |
| Team chat / Ekip sohbeti | Today's mailboxes, rooms and direct talks | The talk |
| Machines / Makineler | All machines, then each machine (Hub, Standby, Machine) | All machines: Health (Needs a look, Fine, Offline), Plans, Map (flat or 3D). A machine: Overview (health, resources, agents), Plans, Updates (Update, Restart, Workspaces cleanup, Forget), Permissions (flow, typing, take over), Settings (name, frame colour, agent settings for this machine) |
| Settings / Ayarlar | This window (Appearance with the gallery, Notifications, Terminal, Keyboard); You (Sign-in, Devices); Your Agora (Agents, Helpers, Shared with agents, Plugins, Audit log, About and updates, Advanced) | The section, with its "Applies to" line |

**What moves and what goes.**

| Today | Goes to |
| --- | --- |
| Needs you place | Home's queue; the right sidebar; counts elsewhere |
| Board place, its views strip and its More | Projects, a project's tab bar; "Board settings" becomes the project's Settings tab |
| Changes place | A project's Changes tab (All projects: every project's changes); an agent's Changes pane |
| Usage place | Machines' Plans (all and per machine) and a project's tokens in its Overview; the quota warning stays in the status bar |
| Office place, Health button | Machines: All machines' Health and Map |
| Right sidebar: Changes, Projects, Team chat, Usage tabs | Removed. The sidebar keeps Needs you and Clipboard, starts as its rail when it has nothing new (Amendment B, 5), and stays folded on Home, which shows the queue itself |
| Tools: Needs you, Projects, Team chat, Usage, Map as panes; pane kinds Fleet, Needs you, Projects, Team chat, Usage, Map, Theme | Removed. Tools keeps an agent's tools beside it (terminal, changes, files, file manager) and Preview. A saved layout (browser storage only, no schema) opens a removed pane as the empty pane with a link to its place |
| `#/machines`, `#/machines/<id>` (Manage) | Machines, the machine chosen; "Manage" goes, choosing a row opens it |
| `#/agent/<id>` (Focus) | Agents, that agent's pane maximised |
| `#/catalog`, `#/catalog/plugins`, `#/audit`, the phone's `#/theme` | Settings › Appearance (gallery), Plugins, Audit log, Appearance |
| The frame before the shell (`agora.shell=off`) | Removed, with the unit tests that draw it moved to the shell |

**Addresses keep landing.** Every old address redirects to its new home, since older desktop apps, notifications, the desktop menu's
Settings… (`#/device`) and links in messages carry them: `#/`, `#/needs`, `#/approvals/<id>` → Home; `#/board`, `#/changes` →
Projects; `#/usage`, `#/office`, `#/machines…` → Machines; `#/agent/<id>` → Agents; `#/device/<section>`, `#/catalog…`, `#/audit`,
`#/theme` → Settings; `#/messages` → Team chat.

**The phone** shows the same places. Its bottom bar becomes Home (with the Needs you count), Agents, Projects, Team chat, Machines;
Settings opens from Home's header; More goes. Start an agent sits in Agents' header, Clipboard and Preview in an agent's screen.

**Words.** Projects / Projeler replaces Board / Pano everywhere, including the terminal client's "Board: …" titles and the manual
(en and tr); the columns are a project's Tasks / Görevler. Map / Harita is the one name of the map (Office, Live Office and 3D Office
go; "3D" is the map's switch). Fleet / Genel durum goes. Health / Sağlık is All machines' section. "Manage" / "Yönet" goes. The status
bar, Home and a machine count by one rule each: machines online of all known, and agents not closed.

**What it keeps.** Amendment A's frame (icon bar, second area, main area, status bar, the Hub and Standby roles), two levels of
navigation (place → item; a tab is a section of the item, not a level), and all of Amendment B.

**Consequences once accepted.**

- `ux/visual-language.md` (vocabulary, budget), `ux/main-window.md`, `ux/shell-chrome.md`, `ux/phone.md`, `ux/settings.md`,
  `ux/task-board.md` and `ux/sidebar-projects.md` change with the slices; the glossary gets Projects for the place.
- Every visual baseline of a moved place changes; e2e scripts that reach a place by its old name move with it.
- The desktop app's Connect screen moves onto the window's tokens and Fluent words, and its Help menu gets more than Safe Mode
  (the audit's desktop part); that is a separate step under ADR-0048.
- Build order, each slice pushed with shots of both themes at 1440, 1024 and phone width: S1 words and addresses (Projects, the
  redirects, one counting rule); S2 the list-and-detail kit (list with its overview row, filter chips, bulk bar, detail header, tab
  bar); S3 Machines (t-11014) with Health, Plans and Map; S4 Projects (t-11008) with its Overview and tabs, Changes and tokens in; S5
  Home's queue, the sidebar trimmed, Tools trimmed, pane migration; S6 Settings scoped, gallery and audit inside, the old frame gone;
  S7 the phone; S8 the desktop app's Connect screen and menus.

**Decided** (the maintainer, 2026-12-19: "önerilerine evet").

- C1: concept A.
- C2: Projects / Projeler replaces Board / Pano.
- C3: the right sidebar keeps only Needs you and Clipboard.
- C4: the place panes leave Tools and the pane chooser (reversed 2026-12-19, see Changed below).
- C5: the phone's bottom bar becomes Home, Agents, Projects, Team chat, Machines.

**Changed** (the maintainer, 2026-12-19 evening, relayed by agent-224, t-11613): "the right sidebar, you deleted everything; we said
polish and you deleted features and screens." So:

- C3 is reversed. The right sidebar has its six subjects again, Needs you, Changes, Projects, Team chat, Clipboard and Usage, on
  Alt+Shift+1 to 6 as before S5b; the places stay as well.
- C4 is reversed. Every place subject is a pane again, in Show…, the pane chooser, the + menu, Tools ▾ and the palette (t-11609).
- No slice removes or hides anything until the maintainer has read the before-and-after table of every slice of Amendments B and C
  since 2026-12-17. On hold: S7a's phone bar (it would drop Needs you and More), S3's step that would take Usage and Map out of the
  icon bar, and the rest of S6.
- The lasting guard: `scripts/e2e-reachable.mjs` opens everything `scripts/reachable.json` lists, at 1440 wide and as a phone, and
  fails on anything missing or a page error. A UI slice runs it before its push and adds a row for what it adds; a row leaves the
  list only with the maintainer's OK.
- The table's questions were answered (the maintainer, 2026-12-20, "önerilerine evet": yes to each recommendation). Q1: Home's
  Needs you group opens a page of every request as a full card, beside the one-at-a-time queue. Q5: Home's right sidebar starts open
  again. Q2, Q3, Q4 and Q6 stay as they are: Changes stays a tab, the raw channel rows and the phone's machine figures stay out, and
  the old frame stays gone. The record is `docs/reviews/2026-12-19-amendment-bc-before-now.md`, section 4.

**Build notes.**

- 2026-12-20, t-11609 (C4 reversed by the maintainer, 2026-12-19: places keep their own place and are also offered as panes). Every
  global panel is a pane again: Overview, Needs you, Projects, Team chat, Usage, Preview, Map and Theme, in Show…, the pane chooser,
  the + menu, Tools ▾ and the palette, where its row reads "<name> pane" so it stands apart from the place's own row. A saved layout that
  holds one draws it, with no "moved" note. The Overview pane of a window nobody arranged stays hidden, since Home is its place.

## Amendment D (2026-12-20, t-12053): Nightfall, a modern window told apart by colour instead of lines

Status: Accepted (the maintainer, 2026-12-20, about 22:15, relayed by agent-224: "evet" to this text as pushed in e598853e5,
with the screens of Agents, Projects, Settings and the phone). Proposed the same day. On 2026-12-20 (relayed by agent-224) the maintainer picked "A · Nightfall" among three directions at about 21:35
("A Nightfall olsun, ikinci tura geçin"). At about 21:50 he gave the brief: "avoid unnecessary lines etc., I won't spell everything out:
it will be a modern UI". At about 21:55 he said "evet" to the blank-page drawings of **Home and the chat** and to the five moves in
decision 7. Agents with panes, Projects, Settings and the two phone screens are drawn the same way and wait for his yes with this text.
The amendment writes all of it down with the tokens and the build order. Drafted by
agent-272. Mockup shots: [mockups/2026-12-nightfall](../ux/mockups/2026-12-nightfall/README.md).

**Why.** Next to other agent workspaces the maintainer finds ours without appeal, in colour, icons and layout alike. Amendment B made
the window consistent. It did not give it a character: grey on black, a plain letter for a logo, small words under the bar's icons, and
lists ruled into boxes.

**Decisions.**

1. **The built-in Dark and Light themes become Nightfall's two sides.** The theme system carries the look (ADR-0113): `tokens.css` and
   `themes/tokens.ts` take these values and stay equal.

   | Token | Dark | Light |
   | --- | --- | --- |
   | `ground` (new, derived: the window's frame behind the canvas) | `#06070c` | `#eaebf0` |
   | `surface-0` (the canvas) | `#0b0d16` | `#f5f6fb` |
   | `surface-1` (cards, the chosen row) | `#121522` | `#ffffff` |
   | `surface-2` (insets: a diff, a code line, a chip) | `#1a1e2e` | `#f0f1f8` |
   | `border` (high contrast and the terminal client only, decision 3) | `#2a2f45` | `#d7dae8` |
   | `text` | `#eef0f8` | `#11131d` |
   | `text-muted` | `#8f94ab` | `#585e76` |
   | `accent` (links, focus, a chosen word) | `#8c7dff` | `#5145e6` |
   | `on-accent` | `#0b0a1a` | `#ffffff` |
   | `brand-from` → `brand-to` (new, derived from the accent: the brand gradient) | `#4060f1` → `#893de8` | `#1367f0` → `#7a45f1` |
   | `on-brand` (new, derived) | `#ffffff` | `#ffffff` |
   | `inset` (new, derived: code, diffs, the terminal) | `#090a11` | `#e9eaf1` |
   | `side` (new, derived: the side column) | `#0f111c` | `#f0f1f5` |

   The new values are derived, never set (ADR-0113's amendment says how), so the table gives what the derivation yields for these two
   themes (`themes/derived.vectors.json`). Corrected 2026-12-20 in N1a-1 with the leader's GO (ADR-0113's amendment says what changed):
   the accepted text had `inset` `#080a10` / `#eff1f7` and `side` `#0e111c` / `#eff1f7`, worked by hand. The state colours, the danger red, the kinds' colours and the agents' colours do not change. Every pair passes the theme editor's
   contrast table on every surface it sits on, ground to `surface-2`: text 14.5:1 or more, muted text 5.3:1 or more, the accent 5.1:1
   or more, `on-accent` on the accent 6:1, and white on either end of the gradient 4.9:1 or more. Today's values
   become a starter theme, **Classic**, so a person who prefers them keeps them in one click.
2. **One brand, used sparingly.** The gradient is drawn only on the mark, the primary button, Send, the current place's tile and a
   progress line. It is never drawn on text, a state or a large area. A soft glow of its two hues sits at the top of the canvas (the
   theme's new `glow` word, ADR-0113's amendment). Amber stays only for "needs you".
3. **Separation by colour, not lines.** The maintainer, about 22:00: "fewer lines, more separation by different colours — that's the soul
   of it". It is the principle of every slice, and of every screen that exists today:
   - Regions are told apart by tone steps: the ground, the canvas, a card, an inset.
   - Where a tone step is not enough, a subtle tint does the work:
     - the request card is warm (the "needs you" hue at 7 % over a card);
     - the chosen row and the chosen place are brand-tinted (the accent at 16 % over a card in Dark, 10 % in Light);
     - code, diffs and the terminal sit in a darker `inset`;
     - the side column sits one step off the canvas (`side`).
   - There are no dividers between rows, no borders on cards, no rule under the top bar and no line beside the bar or the list.
   - A border is drawn only where colour alone fails the contrast table, and then as a 1 px edge of the same hue, never grey.
   - A focus ring and a chosen tab's underline are marks, not separators, and stay. The High contrast theme and `prefers-contrast: more`
     keep today's solid borders.
   - One elevation (ADR-0102): cards carry the theme's soft shadow; the canvas and the tints are tone steps, not a second elevation.
4. **The window's layout.** A deep ground holds the places bar, the top and the list. The work sits on one canvas with large corners
   (`radius-l`), inset from the window's edges. The top bar is the breadcrumb, a centred pill search and three quiet end icons. The
   status bar is words and dots only.
5. **Type and shape.** A page head is 34 px at weight 750 and tracking −0.03em, with its facts line under it as the summary. A list's
   head is 22 px at 700, and a section head 15 px at 650. Body text stays 14 px Inter (Amendment B, K1). Radii are `radius-xs` 8,
   `radius-s` 12, `radius-m` 14 and `radius-l` 20 px, and pills are round. The icon set stays the one we ship, drawn at a 1.6 line.
6. **A mark, kind marks and state dots.**
   - The plain "A" becomes a drawn wing-A mark on the brand gradient: one kit component, used on the top bar, the phone, sign-in and
     the favicon. It holds no product word, so the staged rename (ADR-0188) does not touch it.
   - An agent shows its kind's own mark in a tile tinted with its colour.
   - Its state is a dot on the tile's corner, with a soft halo. The dot breathes while working and pulses while it needs you, and it is
     still under reduced motion.
   - The state's word stays wherever it is shown today. Amendment B's ring stays on heads and on tiles of 32 px and larger. Below
     that, the corner dot replaces it (K4 drew it from 24 px). Colour, shape, motion and text stay the rule.
7. **The five moves the maintainer approved** (2026-12-20, about 21:55, "evet"), before → now. Nothing becomes unreachable:
   1. The places bar's names under the icons → icons only by default, the name on hover and as the accessible name. The labels stay
      a switch in Settings → Appearance ("Show names under the place icons"), today's "icons only" setting turned around.
   2. The right sidebar's tab strip → on Home, a quiet "Changes · Finished" column on the canvas. The other tabs (Needs you, Files,
      Team chat, Usage) stay one click away behind the top bar's panel icon, and on the other places the sidebar keeps its tabs.
   3. Tools ▾ and the theme button in the top bar → items of its "⋯" menu, with the same commands and the same keys.
   4. Home's Working list → cards. Each shows the agent's tile, its machine · project, its last line (mono), a progress line where the
      agent reports a plan (steps done of all, never invented), its model · effort and how long it has worked.
   5. An agent's view tabs (Conversation, Terminal, Files, Changes) → one segmented pill, with the same tabs, keys and addresses.
8. **The chat.** The log is one 760 px column. The person's message is a soft brand-tinted bubble. The agent's reply is plain text,
   with its plan and steps as quiet insets. The composer is a floating rounded card with pill chips (images, Mode, Model, Effort) and
   a round gradient Send. Amendment B's motion vocabulary covers what moves.

9. **What the drawings leave out stays as today.** They are short on purpose, and none of these is a move:
   - Home keeps Amendment B's group "Stopped or idle" under the Working cards. "Finished or failed" is the side column (move 2).
   - A pane's head has today's four views, and the phone agent's head keeps today's buttons (usage, Files, the others).
   - The phone composer keeps today's chips (expand, images, one Mode · Model chip). The desktop's also has Effort, and its image
     button, as today.
   - Phone Home keeps today's order: the request with Review, then Deny; agents grouped by machine, each with its state's word;
     search, Settings and "⋯" at the top.
   - Settings keeps today's sections and their order. The drawing's list is only an example.
   - The phone bar keeps its five places.

**What it replaces.** In Amendment B: decision 2's surface ramp and hairlines (K3), which decisions 1 and 3 replace; the radius scale,
which decision 5 replaces; and decision 4's ring from 24 px (K4), which decision 6 narrows. In Amendment A: the bar's labelled default
and the top bar's Tools ▾ and theme button (moves 1 and 3). In Amendment C: the right sidebar's tab strip on Home (move 2).

**What it keeps.** ADR-0102 whole (one danger red, no stripes, amber only for "needs you", one elevation), the UI vocabulary, the
tokens-only rule, the kit, the complexity budget, Amendment C's places and Amendment B's motion and font. No new font or icon package
is added: the look is CSS and one SVG, about 3 KB gzip on the window's first load (about 739,000 of 776,000 after
t-12050; each slice states its figure).

**Consequences.**

- `ux/visual-language.md` changes its colour, depth, type and shape sections. `ux/main-window.md`, `ux/shell-chrome.md` and
  `ux/phone.md` change with the slices that build them.
- `themes/tokens.ts` stays equal to `tokens.css`, the terminal client's palette test follows the new values, and the theme editor's
  contrast table reads the new pairs.
- Every visual baseline moves: each slice updates the Docker baselines it changes on purpose and says which. `e2e-reachable` stays
  green with its rows unchanged, except the rows that decision 7's moves change, each named with the maintainer's words in its commit.
- Build order. Each slice is pushed alone, with shots of both themes at 1440, 1024 and 390:
  - N1: the tokens, the Classic starter theme, the new theme fields (ADR-0113's amendment) and the mark;
  - N2: the shell (ground and canvas, the places bar, the top bar and its "⋯", the status bar, no lines);
  - N3: the kit (tiles with kind marks and corner dots, rows, cards, insets, the segmented pill, Settings groups);
  - N4: Home (the request card, the Working cards, the Changes · Finished column);
  - N5: the chat (the column, the bubbles, the steps, the composer);
  - N6: Projects (the board's lanes and cards);
  - N7: the phone;
  - N8: the desktop shells checked in WebView2 and WebKit.

## Amendment E (2026-12-26, t-15602): everything has a name

Status: Accepted (the maintainer, 2026-12-28, 14:20, relayed by agent-305: "üçü de evet", to the drawings as they are: this one, the
shape of t-15766 and the agent list as a tree of t-15767). None of the departures below was refused. Drafted by agent-36. What a person
sees changes only after 0.3.108 is out. The drawing, the before-and-after of every place and menu, the contrast and the build order are in
[mockups/2026-12-new-look](../ux/mockups/2026-12-new-look/README.md).

**Why.** The maintainer, 2026-12-26: pages are hard to use, menus hard to find, the board's columns, tasks and buttons hard to see, and
Settings must become far more visual. The window has many good parts that say nothing: icons without names, switches without a title,
choices without their result.

**Decisions.**

1. **One bar with names replaces three strips.** At the left, 224 px wide: search, the places with their counts, and under them the
   projects, pinned first. It folds to icons and remembers it. The icon bar, the list of projects beside Projects and the bottom status bar
   go into it, and the top bar's search, ⋯ and Lock too; the page's head says where one is. Every line of them has a named new place in the
   drawing's table.
2. **The bar may show more than six places.** Needs you, Home, Agents, Team chat, Machines, Usage and Office stand in it, then the
   projects and Settings at the foot. Amendment C's rule 1 stays for what it is about: each subject has one place. Needs you is a way into
   Home's queue with its count, not a second list. Usage and Office are places already.
3. **The phone keeps its five places:** Home, Agents, Projects, Team chat, Machines. The others stay behind ⋯, as today.
4. **The amber fill is two fixed colours that no theme sets,** as the danger red is: `needs-fill` `#fbbf24` and its ink `on-needs`
   `#1c1300`, the same in dark and light. It always has an edge in the theme's own needs-you colour, which also stays the colour of amber
   text, lines and meters. The ink reads at 11:1. ADR-0113 gets a pointer; no theme file changes.
5. **An amber button answers "Needs you" and does nothing else.** A page's one main action keeps the brand gradient.
6. **A choice about looks is a picture of its result,** with a ring and a tick. The theme, light or dark, the card design and a notice are
   chosen this way.
7. **A menu button says its name, then its value** ("Order Priority"). An icon stands alone only where its row names it, with a tooltip.

8. **No hairlines.** Amendment D decision 3 holds: cards and rows are told apart by tone and space. A line is drawn round a field that
   takes typing, round a card that needs the person (its colour says so) and in High contrast. Where a tone step is too small, in light
   for a card on the canvas, the card gets the theme's one soft shadow, not a line.

**Where it departs from `visual-language.md`.** Each can be refused alone.

- *Section tiles.* Settings' sections and empty states carry a small icon on a soft tint of one of the agents' colours. It names a
  subject, never a state, and never uses a state's colour or the danger red.
- *Labels.* A task's label takes one of four hues from its name (violet, teal, sky, slate), where facts are grey tags today. Amber, the
  danger red and the green of "finished" are left out, since a label is no state.
- *Heads.* A page's head is 22 px at 700 instead of 34 at 750, and says the answer where there is one ("Three agents need you").
- *Segments.* The chosen one is a raised thumb without the accent ring.
- *Empty states* have the section tile in place of the line drawing.
- *The right panel* is closed until opened, and then stays open from place to place. On Home it starts open today (Amendment C, Q5); here
  it starts closed there too, because Home itself shows the queue.

**What it keeps.** ADR-0102 whole but for the points above, Nightfall's colours and gradient, its rule that colour and not lines tells
things apart, the state ring and its motion, the fonts, the themes and all 40 card designs, the keys, every address, and Amendment C's
lasting guard: `scripts/reachable.json` stays green, and a row leaves it only with the maintainer's OK.

**Alternative, not proposed.** The same drawing with a faint line round cards and between rows (`&lines=on` in the drawing).

**Consequences.** `visual-language.md`, `main-window.md`, `shell-chrome.md`, `settings.md`, `task-board.md` and `phone.md`
change with the slices that build them. The kit comes first, then the bar, then a page at a time (the drawing's `plan.md`).

## Amendment F (2026-12-31, t-18592): two more motions that tell something

Status: Accepted (the maintainer, 2026-12-31, about 23:22, relayed by agent-304: "zıplama evet, kayma evet", to both motions). The wish
it answers, relayed the same day: "ise ise yarar animasyonlari artir" (more of the animations that are of use). Drafted by agent-36.

**Why.** Amendment B names nine motions. Three things a person waits for need none of a new kind and are shown with those nine: a request
that arrives, an agent whose turn ends, a task that becomes done. Two more things happen in the window that no named motion can tell:

- A task changes its column, often moved by an agent or a flow. Today it is gone from one place and stands in another, and the person
  has to look for it.
- An agent shown as a character finishes. Its ring says so; the character itself, which bobs while it works, only stops.

**Decision.** Two motions join the nine. Each can be refused alone.

1. **Glide.** A card that changes its column moves from its old place to its new one, once, 320 ms, ease out. The card stands in its new
   place at once for the pointer, the keyboard and a screen reader; what moves is a picture of it that takes no press. It glides only
   when both places are in sight and the card was not dropped there by the person's own hand; into a folded column it glides to the strip.
2. **Glad.** A character whose agent ends its turn by itself rises by a sixth of its height and comes back, once, 420 ms, ease out.
   A logo or an emoji stands still.

Everything else of Amendment B stays: only `transform` and `opacity`, the spring only for a press and a selection, no new loop,
still under reduced motion and with the Motion setting off, nothing in the terminal or a hot path. Neither plays at the first sight of a
page, for what a link that came back brings, or when more than eight would play at once.

**Alternative, not proposed.** The other cards of both columns glide to their new places too. It is livelier, but then things move under
the pointer that nobody touched.

**Consequences.** `visual-language.md` ("Motion") names eleven motions. The board's idle CPU and the time to draw a change are measured
before and after.
