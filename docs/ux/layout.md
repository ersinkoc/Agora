# Layout: panes, tab groups and splits (ADR-0068)

![Four agents, 2 × 2, dark](../screenshots/adr68-2x2-dark.png)
![Four agents, 2 × 2, light](../screenshots/adr68-2x2-light.png)
![A pane that follows what needs you](../screenshots/adr68-follow-attention-dark.png)

The centre of the window is a **layout**: a tree of splits, tab groups and panes that the user arranges, saves and shares. The
layout is plain, versioned JSON so every client (the web window and the terminal client; any native client later, ADR-0068 rung 6)
reads and writes the same file. This page is the format's specification and the web window's behaviour. Rung 1 covers the
model, the presets and saved layouts; themes are `themes.md` (rung 2); the panel registry (rung 3) is under "Panels" below;
keybindings and the commands that drive the layout from the keyboard are `keybindings.md` (rung 4); the terminal client (rung 5) is
"The terminal client" below.

## Format, version 1

```
Layout = { "version": 1, "root": Node }
Node   = Split | Tabs | Pane
Split  = { "type": "split", "direction": "row" | "column", "ratios": number[], "children": Node[] }
Tabs   = { "type": "tabs", "active": number, "children": Pane[] }
Pane   = { "type": "pane", "id"?: string, "panel": string, "bind"?: Bind }
Bind   = { "agent": string } | { "follow": "attention" | "selection" }
```

- A **row** split lays its children side by side (in reading order: mirrored in a right-to-left language); a **column** split
  stacks them. `ratios[i]` is child `i`'s share of the split.
- A **tab group** shows one of its panes (`active`, zero-based) behind tabs.
- A **pane** shows one **panel**, bound to something. `id` is a short string unique in the layout; it lets a client keep what a
  pane draws (a live terminal) while the tree around it changes. A missing or repeated id is replaced by a fresh one when read.
- `bind.agent` is the hub-wide agent key (`<machine id>/<agent id>`). `follow: "attention"` shows the next agent that needs
  you; `follow: "selection"` shows the agent selected in the agent list.

### Panels (version 1)

| id | shows |
| --- | --- |
| `fleet` | Home: the fleet console (`fleet-console.md`): what needs you, then every agent as a tile; added with the fleet console, an older window shows it as an unknown panel |
| `terminal` | the bound agent's terminal as a tile of its own (a slim bar with machine, folder and branch, state and text size, then the terminal) |
| `conversation` | the bound agent's chat; for a terminal agent whose machine reads its tool's conversation file (ADR-0168), that conversation, with a composer that types into its terminal (screens `docs/ux/screens/terminal-chat-{dark,light}.png`, `terminal-chat-start-{dark,light}.png`) |
| `agent-tasks` | the bound agent's cards from the board (t-15999): what waits for the person's decision (only where this window may decide and no flow judges the card; else it reads In review, quietly), what is in progress, not started and finished; with none open, the project's waiting cards to give it. Reached from the agent's head card, never offered on its own; an older window shows it as an unknown panel |
| `agent` | terminal or chat, whichever the agent has (and its summary once it has ended) |
| `approvals` | what needs you (requests waiting for your OK) |
| `changes` | the changed files of the bound agent's folder and the diff of the one chosen, side by side or unified; unbound it asks which folder (the ones with changes first) |
| `files` | the bound agent's folder as a tree, a file with syntax colours and its changed lines, search by name; read-only |
| `manager` | the file manager of the bound agent's folder: a sortable, filterable list with a folder tree, a breadcrumb and a preview; read-only (added with the tool panes; an older window shows it as an unknown panel) |
| `tasks` | Projects |
| `messages` | team chat between agents |
| `usage` | tokens, context and time (no money) |
| `map` | a live map of the fleet (ADR-0129): the hub, the machines around it, each machine's agents and helpers; mesh messages move along the lines; an agent opens on a click; an older window shows it as an unknown panel |
| `preview` | an agent's local web app, on its own origin (ADR-0088): the previews this browser opened, opening a port on a machine, the machines' suggestions; an older window shows it as an unknown panel |
| `theme` | the theme editor (`themes.md`); added in rung 2, an older window shows it as an unknown panel |
| `empty` | a chooser: an agent, "what needs you next", "the selected agent", or one of the panels above |

**Panes beside their places** (t-11609; the maintainer, 2026-12-19, reversing [ADR-0024 Amendment C](../adr/0024-simplicity-and-visual-quality.md)'s
C4). `fleet`, `approvals`, `tasks`, `messages`, `usage` and `map` each have a place of their own, and `theme` is also Settings ›
Appearance, yet each is offered as a pane too, as before S5a: in Show…, the empty pane's chooser, the + menu, Tools ▾ and the palette
(`panel.<id>`, named "<name> pane" there, apart from the place's own row). A saved layout that holds one draws it. In the window's shell the `fleet` pane a window nobody arranged opens on is not
drawn (Home is its place); one the person put in their layout is.

A panel id this client does not know (a newer client's panel) is kept in the layout and drawn as a visible
**"unknown panel"** placeholder; it never fails the layout. A `bind` this client does not understand is dropped, the pane
shows unbound.

### The panel registry (rung 3)

The web window draws every pane from a **registry** of panels (`apps/web/src/layout/panels.ts`; the built-in panels'
drawings are in `builtinPanels.tsx`). The pane body, the pane's name, **Show…**, the empty pane's chooser and the command
palette's tools look the id up in it. The layout model still names its two defaults itself: a new pane is `empty`, and showing
an agent makes a pane `agent`.

- **What a panel registers:** its id; the Fluent key of its name; its **kind**; what it **binds** to; whether it **streams**;
  whether it stands **alone** without a pane bar; and its drawing.
  - Kinds:
    - `global`: about no one agent; offered in Show… and the chooser.
    - `tool`: one agent's folder or terminal; offered too, and bound to nothing it draws its own folder chooser.
    - `agent`: the agent's own view; reached by showing an agent, never offered.
    - `chooser`: the empty pane, which the window draws from the registry.
  - Binds: `nothing` or `agent` (a key, following attention or following the selection).
  - Order: Show… lists the global panels, then the tools; the chooser lists the tools, then the global panels. The registry
    keeps the order they were registered in.
- **Inputs:** a drawing is a function of one context, frozen at the top level (TypeScript `readonly` keeps the built-in
  panels from changing what is inside it):
  - the pane's id and the panel id;
  - its binding and the agent that resolves to now, for a panel bound to an agent only;
  - read-only slices of the window's state (agents, machines, requests, tasks, messages, usage, the time, the link);
  - the reads the window can make (an agent's chat, files, diff, history, helper grants), each absent when it cannot;
  - the bound agent's terminal, only for a panel that streams.

  A drawing never gets the layout, the connection, the store or the signing key. It draws only the pane's body; the window
  draws the pane bar (name, avatar, state, tools), where ADR-0114's plugin marker goes.
- **Outputs:** a typed set of actions the window gives it, wrapping the paths the window already uses: rebind this pane to
  another agent, open an agent or a tool, review, history, files, Needs you, Changes, remove, resume, start, retry, answer a
  request, send a prompt, an agent's settings, close an agent, give a task. Every command a panel sends goes through them;
  the paths the app installs as React context (close, an agent's settings, give) are provided again inside each built-in panel
  from its own actions. Anything signed is signed by the window behind the action, never by the panel. Local preferences (text
  size, grouping, the theme editor's own themes) are not commands and stay where they are.
- **Streaming:** `streams` (Terminal and the agent's own view) is what the stream plan reads, and only such a panel is given a
  terminal. Only panes on screen are drawn, so only they subscribe (see Performance).
- **Unknown ids:** an id the registry does not have, or a panel that cannot draw in this window, shows the "unknown panel"
  placeholder under the window's pane bar. An id is registered once: a later panel with a taken id is left out.
- **Host-set facts:** `kind` (above all `chooser`), `streams`, `lone` and `label` are the window's to set. A plugin bridge
  sets them itself and never takes them from a plugin's manifest: `lone` would drop the window's pane bar and with it the
  plugin marker, `streams` would hand out a terminal, and a plugin's own `label` (a Fluent key) could pose as "Needs you".
- **Not for plugins as it is:** this context is the built-in panels' and carries much that ADR-0114 says a plugin may never
  have: requests and the answers to them (resolve, the answer guard), pairing, helper grants, sending a prompt, starting and
  resuming agents, terminal sessions that can type (`sendInput`), and each agent's terminal preview. A plugin panel never
  receives `PanelContext`, `PanelState` or `PanelActions` as they are, only a separate projection the plugin bridge builds,
  filtered by the capabilities the person granted (`pane.context`, `agents.read`, …).
- **Plugins (ADR-0114 build step 2, `plugins.md`):** the plugin bridge (`apps/web/src/plugins/registry.tsx`) registers each panel of a
  loaded, granted plugin after the built-ins as `plugin.<plugin id>.<panel id>`, with `kind` `global` or `tool`, never `lone` or
  `streams`, the Fluent label "Plugin", and the plugin's name as plain text (`plugin`, which the pane's name and the pane bar's marker
  read). Its drawing turns the pane's context into the plugin view at once and gives the sandboxed frame (the hub's `/plugin-frame.html`) only that.

## Reading a layout (validation)

Every layout from outside (this browser's storage, an imported file) is read through one function that never throws:

0. Larger than **256 KiB** (as the terminal client's cap for the same files): refused (`layout-error-too-big`). A chosen file over
   it is refused before it is read; pasted text is measured in bytes.
1. Not JSON: refused (`layout-error-json`).
2. Not an object with an integer `version` ≥ 1 and a `root` node of a known `type`: refused (`layout-error-invalid`). A split
   with an unknown direction, a pane without a `panel`, a split inside a tab group are refused the same way.
3. `version` greater than 1: refused with "made by a newer version" (`layout-error-newer`). Nothing of it is guessed.
4. Normalised: ratios that are missing, of the wrong count, not finite or not positive are shared out equally; ratios are
   scaled to sum to 1; an empty split or tab group is dropped; a split with one child is replaced by that child; a split inside
   a split of the same direction is merged into it (ratios multiplied); a tab group inside a tab group is flattened; `active`
   is clamped. An empty tree is one `empty` pane.
5. Limits: at most **32 panes** (`layout-error-too-many`) and at most **6 levels** from the root to a pane, counting the pane
   (`layout-error-too-deep`).

A stored layout that cannot be read (or that a newer version wrote) is ignored and the window starts from the default; an
imported one shows the error in the import window and changes nothing.

## Operations

All changes go through one pure reducer (`apps/web/src/layout/engine.ts`). When a placement would need a seventh level, the
window tries a sibling in the existing split, then a tab where it fits. The requested pane comes to the front.
From 24 panes onward the layout menu and the focused pane show the count. At 32, a request for another pane offers a choice
of panes to close, longest unused first in this visit. The suggestion considers only empty, agent, terminal and conversation panes, skipping waiting requests and drafts. You can close one explicitly. Its conversation keeps the draft.
Closing a pane keeps its agent running. Cancel leaves the arrangement alone. When opening a project, the choice also reports how many more agents did not fit. Imports outside the limits still show their error.

- **Split right / split down**: a new `empty` pane beside the pane (beside its whole tab group when it is a tab). Inside a
  split of the same direction the pane's share is halved; otherwise the pane and the new one form a new split, half each.
- **Close**: the pane goes; in a split its siblings take its space in proportion; a split left with one child collapses; the
  last tab closes its group; the last pane leaves one `empty` pane (the window's welcome).
- **Close many** (t-3729), in one step: the other tabs of a group, the tabs after one (to the right), a whole group, or every pane.
  The tab it was chosen on keeps the front and the focus. Closing only closes the views: the agents keep running.
- **Reopen** a closed pane: the newest pane closed in this visit (kept in memory, at most 20; empty panes are not kept, and one whose
  agent is gone is skipped) comes back as a tab beside the pane in focus, under a new id, or in place of the window's one empty pane.
- **Resize**: moves the line between two siblings; neither gets less than 10 % of the split.
- **Swap** two panes; **move** a pane to another pane's edge (before, after, above, below: beside it) or centre (as a tab
  there); **take out of the tabs** (beside its group).
- **Activate** a tab; **focus** a pane (keys and "open" go there).
- **Maximize** one pane (drawn alone) and **restore** (the tree as it was; nothing is changed by maximizing).
- **Bind**: show an agent, follow attention, follow the selection, or another panel.
- **Preset** applied to a list of agents (see below); **open** an agent (below); **prune** agents that are gone (a tab closes,
  a pane of its own stays in place, `empty`); **replace** with a saved or imported layout.

Pane ids are kept: a resize, swap, move or a preset that keeps an agent keeps its pane id, so its terminal is not re-created.

## Presets

Names are columns × rows. Panes are filled with the given agents in order, row by row; agents beyond the last cell become tabs
in the last pane; cells without an agent are `empty`. In the window the list is the agents already shown, then the running ones.

| Preset | Tree |
| --- | --- |
| 1x1 | one tab group of all agents (the window before layouts) |
| 2x1 | row of two |
| 1x2 | column of two |
| 2x2 | column of two rows of two |
| 3x2 | column of two rows of three |
| focus | row: one pane (70 %) and a column of three (30 %) |

### Examples

1x1:
```json
{ "version": 1, "root": { "type": "tabs", "active": 0, "children": [
  { "type": "pane", "id": "p1", "panel": "agent", "bind": { "agent": "laptop/agent-1" } },
  { "type": "pane", "id": "p2", "panel": "agent", "bind": { "agent": "vps/agent-7" } } ] } }
```

2x1 (side by side) and 1x2 (stacked):
```json
{ "version": 1, "root": { "type": "split", "direction": "row", "ratios": [0.5, 0.5], "children": [
  { "type": "pane", "id": "p1", "panel": "agent", "bind": { "agent": "laptop/agent-1" } },
  { "type": "pane", "id": "p2", "panel": "agent", "bind": { "follow": "attention" } } ] } }
```
```json
{ "version": 1, "root": { "type": "split", "direction": "column", "ratios": [0.6, 0.4], "children": [
  { "type": "pane", "id": "p1", "panel": "terminal", "bind": { "agent": "laptop/agent-1" } },
  { "type": "pane", "id": "p2", "panel": "approvals" } ] } }
```

2x2:
```json
{ "version": 1, "root": { "type": "split", "direction": "column", "ratios": [0.5, 0.5], "children": [
  { "type": "split", "direction": "row", "ratios": [0.5, 0.5], "children": [
    { "type": "pane", "id": "p1", "panel": "agent", "bind": { "agent": "laptop/agent-1" } },
    { "type": "pane", "id": "p2", "panel": "agent", "bind": { "agent": "laptop/agent-2" } } ] },
  { "type": "split", "direction": "row", "ratios": [0.5, 0.5], "children": [
    { "type": "pane", "id": "p3", "panel": "agent", "bind": { "agent": "vps/agent-1" } },
    { "type": "pane", "id": "p4", "panel": "agent", "bind": { "follow": "selection" } } ] } ] } }
```

3x2:
```json
{ "version": 1, "root": { "type": "split", "direction": "column", "ratios": [0.5, 0.5], "children": [
  { "type": "split", "direction": "row", "ratios": [0.3333, 0.3333, 0.3334], "children": [
    { "type": "pane", "id": "p1", "panel": "agent", "bind": { "agent": "a/1" } },
    { "type": "pane", "id": "p2", "panel": "agent", "bind": { "agent": "a/2" } },
    { "type": "pane", "id": "p3", "panel": "agent", "bind": { "agent": "a/3" } } ] },
  { "type": "split", "direction": "row", "ratios": [0.3333, 0.3333, 0.3334], "children": [
    { "type": "pane", "id": "p4", "panel": "agent", "bind": { "agent": "b/1" } },
    { "type": "pane", "id": "p5", "panel": "changes" },
    { "type": "tabs", "active": 0, "children": [
      { "type": "pane", "id": "p6", "panel": "agent", "bind": { "agent": "b/2" } },
      { "type": "pane", "id": "p7", "panel": "agent", "bind": { "agent": "b/3" } } ] } ] } ] } }
```

Focus + strip:
```json
{ "version": 1, "root": { "type": "split", "direction": "row", "ratios": [0.7, 0.3], "children": [
  { "type": "pane", "id": "p1", "panel": "agent", "bind": { "follow": "attention" } },
  { "type": "split", "direction": "column", "ratios": [0.3333, 0.3333, 0.3334], "children": [
    { "type": "pane", "id": "p2", "panel": "agent", "bind": { "agent": "laptop/agent-1" } },
    { "type": "pane", "id": "p3", "panel": "agent", "bind": { "agent": "laptop/agent-2" } },
    { "type": "pane", "id": "p4", "panel": "approvals" } ] } ] } }
```

## The web window

- **Layout menu** (title bar; each item is also a command in the palette, with keys of your choice, `keybindings.md`): the six presets, Maximize/Restore (the pane in focus), Save layout as…, Saved layouts…
- **Theme packs** ([themes.md](themes.md#theme-packs)) carry saved layouts: importing one adds them to Saved layouts (a taken name gets a
  number, never replacing one). A pack's layout names panels only (never an agent), and a plugin's panel in it shows the "unknown panel"
  placeholder until that plugin is installed and allowed, which a pack never does.
  (use, rename, delete), Export (downloads `layout.json`), Import… (paste or choose a file; errors are shown, nothing changes),
  Reset layout. In the desktop app it ends with Zoom: Zoom in, Zoom out and Actual size (t-3985).
- **Pane bar**: a tab group shows its tabs (drag a tab, arrows/Home/End move, Delete closes), each agent's tab with its avatar,
  name and state; a pane on its own shows the agent's avatar, name, state and machine (or the panel's name), and "Follows what
  needs you" / "Follows the selection" when it does. Buttons: split right, split down, maximize (restore while maximized),
  **Pane options** (Show…, Move to…, Swap with…, Take out of the tabs, Close), close. A narrow pane folds split and then
  maximize into Pane options, which has them too, and below that shows the avatar alone with the name as its tooltip
  ([main-window.md](main-window.md), "Narrow panes"). The pane in focus has an accent line; one whose agent needs you has an amber one.
- **Right-click menu** on a tab and on a pane's name (t-3729; also Shift+F10 or the Menu key on a focused tab, and a long press on a
  touch screen): Close (tab or pane), Close other tabs, Close tabs to the right, Close all tabs here, Close all (these two say that
  the agents keep running), Reopen closed tab, Split right, Split down, Take out of the tabs, Maximize/Restore, Copy agent name. Each is
  also a command in the palette (`keybindings.md`); Ctrl+W closes the pane in focus and Ctrl+Shift+T reopens the last closed one.
- **Context menus** (t-5511): the web window takes a right click when it can offer actions. The desktop window also prevents a WebView menu on blank space. Where no element has a menu
  of its own, the window's answers by what is under the pointer: a text field gets **Cut**, **Copy**, **Paste** and **Select all** (as
  the field allows: nothing to cut in a read-only one, nothing copied from a password field; Paste reads the clipboard only when it is
  pressed, the browser may ask first, where it cannot be read Paste is not offered, and where the read is
  refused, as in the desktop app on Linux, the window says which keys paste), a link **Open link** and **Copy link**,
  and selected text **Copy**. An element with its own menu puts **Copy** first when text is selected in
  it. A terminal has its own: **Copy**, **Paste** (through the same line-break question as any paste), **Select all**, **Find…**; while
  its program takes the mouse, a right click is the program's and Shift+right click opens the menu (`terminal-fidelity.md`). Shift+F10
  and the Menu key open the same menus on a focused field, link or terminal. A plugin's frame keeps its own right clicks. A long press
  on a row, link, field or selection opens its menu. Fields keep the system's editing menu where the browser cannot read the clipboard.
  In the window shell the rows with a ⋯ or a card menu answer a right click with the same items: a project row on Home and Board its
  project menu, a machine row on Home and Machines the machine card's (Start an agent here while it is online, Copy machine ID, …),
  and a row in Needs you its agent's menu, never Allow or Deny, which stay on the signed request. In the 3D Office an agent's name tag
  on its floor, and the agent itself in the scene (where a left click would select it), answer a right click with its agent's menu
  (t-5511), named above its first row (state dot and name), since two agents can stand close together; a right drag still pans the
  camera and opens none, the ground opens none, and walk mode opens none.
  The desktop shell disables developer tools in release builds and prevents the WebView menu at the window boundary, including while the page is
  loading. Its connection screen provides its own edit menu for the address and certificate. Keyboard paste remains available
  when the engine does not expose a clipboard reader to that screen.
- **Tools** in the window bar, the command palette and a tab group's **+** open panels beside the focused pane or bring an
  existing panel forward. The **Preview** shortcut opens the app chooser for the owner. It offers previews opened on this device,
  reports from agents with an explicit **Open**, and manual port entry. On a phone, **Tools** opens the same Preview as a full screen
  with **Back**.
- **Dragging**: use a mouse or pen to drag a tab or a pane's bar. Within a quarter of an edge, the highlight shows the half of the
  pane where the tab will dock. This also splits an unsplit tab group, leaving the other tabs together. The middle joins another
  pane as a tab, and dropping on an existing tab puts the dragged tab in its place. A lone tab has no drop preview on itself.
  Escape cancels. Use Pane options or the command palette for Split right, Split down and Move to…. A finger scrolls the tab strip.
- **Dividers** are `role=separator` with `aria-orientation`, `aria-valuenow` (the line's place in its split, in percent) and
  min/max: drag them, or focus one and use the arrows (Shift: bigger steps; Home/End: the limits). Panes are `role=region` with a
  label (`role=tabpanel` in a tab group).
- **Selecting an agent in the list**: a pane that follows the selection shows it; otherwise it comes to the front where it is
  shown, or opens as a new tab in the pane in focus (filling it when it is empty). Selecting the agent already in front leaves it
  there; its tab closes by its ×, Delete on the tab, Close in its menus, or `w`.
- **Follow attention**: each such pane shows a different agent that needs you, oldest first, keeps it while it still needs you,
  then moves on; with nothing waiting it says so.
- **Phones** (narrower than 700 px): no tiling; every pane is a tab of one group and only the pane in focus is drawn. The saved
  layout is unchanged. Since ADR-0067 rung 2 a phone shows its own single column instead of the window ([phone.md](phone.md)), so
  this narrow mode is what the layout engine does if the window is ever drawn that narrow; the saved layout is kept for wider ones.
- **Until you arrange it** (no layout action yet), the window opens up to four running agents as tabs of one pane, as before;
  any change you make stops that. Reset layout starts over.

## The terminal client (rung 5)

The terminal client (`agora tui`) has the same model in Rust (`crates/agora-tui/src/layout/`): the format and its reading (`tree.rs`,
the same rules and refusals as above, never a panic), the reducer and the presets (`engine.rs`), what is on screen and what streams
(`streams.rs`, `view.rs`) and the files (`store.rs`). A layout made in either client opens in the other:
`crates/agora-tui/src/layout/testdata/web-layout.json` was written by the web's own reducer and serialiser, and a test reads it and
writes it back as the same JSON; the file the Rust writer makes was also read back by the web's parser as the same layout.

- **Agents with matching names.** When two rows would read the same across machines, their addresses come first in the tree and tabs.
  A long shared machine prefix is shortened there. Stop, remove and request questions include the address and machine name when the
  agent name is ambiguous. Resume and Start again also distinguish repeated local IDs.
- **Narrow terminals.** The folder picker shortens long paths and machine names in the middle and keeps its cancel key at 60 columns.
  After a machine restart the tree shows the available resume and start-again keys. Viewers see the state alone.
- **The tabs are the 1x1 layout.** Until you tile, the client is as before: the agents you open are tabs. A layout that is one tab
  group of agents is drawn as those tabs; any other layout is tiled.
- **Drawing:** each pane on screen has a one-line bar (the agent's name or the panel's; a tab group's tabs as `1:name 2:name`; `!`
  before one that needs you; the pane in focus in the accent while it has the keyboard, in bold otherwise; "maximized · z restores")
  and its body under it. Panes side by side are parted by a line; stacked panes by the lower one's bar. When a pane would be narrower
  than 12 columns or lower than 3 rows, every pane is drawn as the tabs of one group with the pane in focus in front (the web's narrow
  mode); the layout itself is unchanged. While tiled, the inspector shows itself only when the middle keeps 120 columns (`i` still
  shows or hides it).
- **Panels it draws:**

  | id | in the terminal client |
  | --- | --- |
  | `terminal` | the bound agent's terminal |
  | `agent` | its terminal; a chat agent's conversation in the pane in focus (another pane says to move there) |
  | `approvals` | Needs you: each agent that waits, with its state. Answering stays where it was: y / n in the list, Alt+Y / Alt+N in the agent's pane |
  | `fleet` | the agent list, read-only |
  | `messages` | Team chat (M8.9): the newest message first, who wrote to whom and how long ago, then its text cut to two lines, as plain text (`crates/agora-tui/src/traffic.rs`, from the snapshot's recent messages, folded as the web window folds them); among them by time the accepted-task notices (ADR-0130): the owner's channel notices of each Review-enabled project and this person's own, read while the panel is on screen and again after each hint the hub sends |
  | `map` | Map (M8.9, ADR-0129 as text): the hub, its machines by name (an offline one dim, with when it was last seen), each machine's agents with their helpers under them, and how many of the recent messages each agent wrote or got |
  | `usage` | Usage (M8.9): tokens and context per machine, project and agent, heaviest first, and the plan limits each tool reported (fresh with when it resets, out of date, or reset with no new reading; ADR-0091), as the web panel; no money (`crates/agora-tui/src/usage.rs`) |
  | `tasks` | Shared tasks (M8.9): every project's board that has tasks, Backlog, Doing and Done as the board shows them, read-only; `b` in the agent list opens the selected agent's board to give a task |
  | `changes` | Changes (M8.9): the files the pane's agent changed, each with its lines added and removed (a secret file's counts only, ADR-0080; a file the machine names that the cut diff text does not reach says "not read", ADR-0071), asked of its machine when the agent comes on screen and again after its folder's count of changed files or its state moves (at most every 5 s, one machine per turn of the loop), or at once on Shift+F; an edit that leaves the counts as they are, or one in a file Git ignores, shows at the end of the turn, here as in the window's Files and Changes (Refresh there reads at once): Agora does not poll an open file for it; `r` in the agent list shows the whole diff |
  | `conversation` | Conversation (M8.9): the pane's chat agent's conversation, its last lines that fit, read-only with a hint to move there to write; an `agent` pane of a chat agent without the keyboard shows the same. Each is followed on a chat stream of its own while it is on screen (one opened per turn of the loop, the last 500 entries kept) |
  | `files` | Files (M8.9): the pane's agent's top folder, folders first, the entries that hold changed files marked and a secret file marked private (ADR-0080); `o` in the agent list browses it. Asked of its machine as the Changes panel's diff is (when the agent comes on screen, again after the same signs, at most every 5 s), in a turn that asked no diff for a Changes panel |
  | `manager` | File manager (M8.9): the same folder as a list with each file's size (a secret file's never), the changed entries marked with `*`, and how many folders and files it holds and their size |
  | `empty` | how to show an agent here |

  Every other panel (`preview`, `theme`, a plugin's) is kept and drawn
  as a placeholder naming it: "Theme: open in the window to see it." An id no client knows says "Unknown panel “…”: open in the
  window to see it." A plugin's panel the window does not have is never named by its id: its bar says **Plugin panel** and the pane
  says that plugins are off in safe mode, or that the plugin is not added in this browser.
- **Keys** (in the agent list: from a pane, Ctrl-] or F12 first, since inside a pane every key is the program's). Digits are free in
  the list and the same on every keyboard layout (no AltGr); 1, 2, 4 and 6 are the number of panes:

  | key | does |
  | --- | --- |
  | 1 | 1x1 (one pane with tabs) |
  | 2 | 2x1 (two side by side) |
  | 3 | 1x2 (two, one above the other) |
  | 4 | 2x2 |
  | 5 | focus + strip (one large, three small) |
  | 6 | 3x2 |
  | h / l | the pane before / after (in a window too small to tile, the tab before / after) |
  | z | maximize the pane in focus / restore |
  | Enter | show the selected agent: where it is shown, else in the pane in focus (filling it when it is empty, as a new tab otherwise) |
  | w | close the pane in focus (its agent keeps running) |
  | Alt+1…9 | a tab of the pane in focus (also inside a pane) |

  A click in a pane moves the keyboard there; a click on a tab in a bar brings it to the front. The commands (Alt+K, or Ctrl K in the
  list) add: the presets, Maximize / Restore, Split right, Split down, Close pane, Next pane, Swap with the next pane, Move to the next
  pane as a tab, Take out of the tabs, Make this pane wider / narrower / taller / shorter (5 % of its split), Show here: Needs you,
  the fleet, what needs you next or the agent selected in the list, Save layout as…, Use layout “…”, Delete layout “…”, Reset layout.
  These keys are commands with ids (`layout.preset-2x2`, `layout.maximize`, …) in the keybindings file's format
  ([keybindings.md](keybindings.md#the-terminal-client)), which the console reads when it starts; these are the defaults.
- **Saved layouts, import and export:** each saved layout is a file `layouts/<name>.json` in the client's Agora folder
  (`$AGORA_HOME`, else `~/.agora`, beside `themes/` and `tui-theme`), holding exactly what the web window's Export writes and its Import
  reads. So saving here is exporting (import that file in the web window), and a `layout.json` exported from the web, put in that
  folder, is listed here as "layout". A name is a file name (not hidden, at most 60 characters, none of `/ \ : * ? " < > |`); saving
  under a name that exists replaces it; at most 50 are listed. A file over 256 KiB is refused before it is read; one that cannot be
  read or that a newer version wrote says why, and nothing changes.
- **The arrangement in use** is `tui-layout.json` beside `tui-theme` (`{ "version": 1, "layout", "focus", "zoom" }`, the object the web
  keeps in its storage). It is written when it changes (looked at only after a key, a click or a snapshot) and read at the start.
- **Agents that are gone:** a pane of an agent that its machine, online, no longer has is pruned as in the web (a tab closes, a pane of
  its own stays, empty); this holds for the tabs too. An agent of a machine that is offline or not listed stays, since the hub cannot
  say it is gone, and a snapshot with no agent at all prunes nothing.
- **Performance (ADR-0022, decision 7):** only panes on screen are watched. The client takes the terminals to watch from the same
  placement it draws (`App::tile_streams`): a tab behind another, every pane behind a maximized one, and every pane but the one in
  focus in a window too small to tile hold no stream and are closed when they leave the screen. Two panes of one agent share its
  stream; the pane in focus uses the client's own stream as before. Keys are read every turn of the loop before any stream (2 ms waits
  while typing); then the pane in focus takes at most 256 stream items, as before, and every other pane at most 32 (with the node's
  16 KiB chunks, 512 KiB: about 5 ms of feeding at the 100 MB/s `examples/pane_timing.rs` measures for a pane). So floods in other panes
  cost the keyboard and the pane being typed in about 5 ms per flooding pane per turn, never a pane's whole backlog; what does not fit
  waits for the next turn, and a stream that falls too far behind is watched again for its screen. Each terminal on screen is sized to its pane once per size, as the web window reports every tile (the hub keeps the
  smallest size a terminal is shown at); the terminal this client runs in is never sized. `streams.rs` and `app.rs` test the
  subscriptions with fakes (a 2 × 2 watches four, a tab behind none, maximize one, too small one, a chat or another panel none).

## Storage

This browser's `localStorage`: `agora.workspace.v1` holds `{ version: 1, layout, focus, zoom, touched }`; `agora.layouts.v1`
holds `{ version: 1, items: [{ name, layout }] }` (at most 50; names up to 60 characters; saving under an existing name
replaces it). Reads and writes are guarded: unavailable or full storage keeps the layout for the visit only. On the first
visit after this change, the tabs the window had open (`agora.layout`) become one tab group with the same tab in front (two
or more watched side by side become a 2 × 2 grid of the first four, the rest as tabs). Syncing layouts through the hub per
user is optional and later (ADR-0068).

## Performance (ADR-0022)

Only panes on screen hold a terminal stream: a tab behind another, every pane hidden by a maximized one, and every pane but
the one in front on a phone draw nothing and have unsubscribed. Panes are drawn flat, keyed by pane id, so resizing, swapping,
moving or applying a preset that keeps an agent never re-creates its terminal, and a divider keeps keyboard focus while it moves.
Typing goes straight to the terminal's own connection (input outranks output), so a flood in one pane does not hold up another.
`apps/web/src/layout/streams.test.ts` checks the subscriptions with fake sources; `scripts/e2e-layout.mjs` checks them in a
real browser.
