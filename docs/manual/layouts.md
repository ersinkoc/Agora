# Layouts: arrange panes in a file

A **layout** is a tree of splits, tab groups and panes, as plain JSON. The web window and the terminal client read and write the same
file, so a layout made in one opens in the other.

## Where it goes

- **Terminal client:** each saved layout is `layouts/NAME.json` in the Agora folder (`$AGORA_HOME`, else `~/.agora`). The name is
  a file name: not hidden, at most 60 characters, none of `/ \ : * ? " < > |`. At most 50 are listed. In `agora tui`, open the
  commands (Alt+K, or Ctrl K in the agent list) and choose **Use layout “NAME”**. The arrangement in use is kept in `tui-layout.json` there;
  the client writes it, so leave it alone.
- **Web window:** in the top bar, choose **⋯ → Layout → More → Import…** and paste the contents or select the file.
  **Export** in the same menu downloads `layout.json` in the same format.

If an imported file is not a layout, the window names the first invalid field or says when the file is nested too deeply.

## Open panes in the window

An agent's pane head shows its project, machine and Git branch when available. On a narrow pane or a phone,
these fit on a second line. Choosing an agent brings the pane that follows the selection to the front.
If no pane follows the selection, the agent opens in the pane in focus.

At 32 open panes, choose a pane to close before opening another. The list is **Longest unused first**.
**Closes first** marks the suggested pane; choose **Close this pane and open** to use it, or close a different pane.
The suggestion skips waiting requests, unsent drafts and views that may hold unsaved edits.
If none is suitable, choose one yourself. Closing a pane keeps its agent running.

## Format, version 1

```
Layout = { "version": 1, "root": Node }
Node   = Split | Tabs | Pane
Split  = { "type": "split", "direction": "row" | "column", "ratios": [number, ...], "children": [Node, ...] }
Tabs   = { "type": "tabs", "active": number, "children": [Pane, ...] }
Pane   = { "type": "pane", "id": string, "panel": string, "bind": Bind }      ("id" and "bind" are optional)
Bind   = { "agent": "MACHINE/AGENT_ID" } | { "follow": "attention" } | { "follow": "selection" }
```

- A `row` split puts its children side by side; a `column` split stacks them. `ratios[i]` is child `i`'s share.
- A tab group shows its pane number `active` (from 0) in front.
- A pane shows one **panel**. `id` is a short name unique in the layout; a missing or repeated one is replaced when read.
- `bind.agent` is an agent's key on the hub: the machine id, `/`, the agent id (`laptop/agent-1`). `follow: "attention"` shows
  the next agent that needs the person; `follow: "selection"` shows the agent selected in the agent list.

Panels:

| Panel | Shows |
| --- | --- |
| `fleet` | Home: what needs the person, then every agent |
| `agent` | the bound agent's terminal or chat |
| `terminal` | the bound agent's terminal |
| `conversation` | the bound agent's chat |
| `agent-tasks` | the bound agent's tasks from the project's board; reached from the agent's own window |
| `approvals` | the requests that wait for the person |
| `changes` | the bound agent's changed files and their diff |
| `files` | the bound agent's folder as a tree, read-only |
| `manager` | a file manager of the bound agent's folder, read-only |
| `tasks` | the shared tasks |
| `messages` | messages between agents |
| `usage` | tokens, context and time |
| `map` | a live map of the hub, the machines and their agents, with the messages between them, plus the 3D campus in the web and desktop window |
| `preview` | an agent's local web app (a port you opened on one of your machines), in a frame of its own (in the desktop app on macOS, Windows and Linux it opens inside the app; in the web window, or when the app cannot open it, it opens in your browser) |
| `theme` | the theme editor (web window) |
| `empty` | a chooser |

A panel this client does not know is kept and shown as a placeholder; it never fails the layout. The terminal client draws
`terminal`, `agent`, `approvals`, `fleet`, `messages`, `map`, `usage`, `tasks`, `changes`, `conversation`, `files`, `manager` and
`empty` (the eight before `empty` as text, read-only), and shows the others as "open in the window to see it".

## Previews and dev servers

A preview reaches the app as `localhost:<port>` on its machine, and its requests carry your Agora's preview address as their origin, in
the browser and in the desktop app alike. A dev server that checks where a request comes from may refuse that origin. In Next.js,
a hot reload that never connects (the page loads, but changes don't appear until you reload) means the dev server refused it: add
your Agora's host name to `allowedDevOrigins` in `next.config`. A machine that does not trust the device you opened the preview
from refuses it; run `agora wing trust --from-hub` on that machine and accept the device.

If you press Esc while picking an element in **Preview**, use **Last note · Select to copy** to copy the note in
the same session. A new selection starts with an empty note. **Forget note** clears the saved text.

## The 3D office

In **Office**, look under **Just now** for requests. A history icon and **Asked earlier** mark a past request.
**Needs you** means the agent is waiting now, even if you already answered an earlier request from it.

Choose **Office** on the left. Desktop starts in **3D** and a phone starts in **Plan**. Each remembers your last choice. Choose **Map** for the flat view.
In the command palette, **Map** and **Harita** also find **Office**. To open a map in a pane, choose **More → Tools → Map** in the top bar,
then select **3D** in the pane. On pages with a map icon in the title bar, choose it to fill the window with the map.
Choose **Back to the window** or press Esc to return.
Machines are buildings, projects are floors, and each
running agent gets a desk. Choose a building, floor or agent from the scene or the directory. A building of one floor opens on that
floor, with the building in the location bar. A building of several floors fills the view, and its list shows each floor's agents
that need you, work and do neither, its tasks in progress, and its last change while Office was open. Floors with an agent that
needs you come first.
**Symbols and keys** under the title explains the pictures and the state colours.

Use **Time** at the bottom of the scene to keep the lighting on **Day**, **Evening** or **Night**.
The default, **Local time**, uses the clock on the device displaying Office. Day starts at 06:00,
evening at 17:00 and night at 20:00. In the evening and at night, lamps light the workspaces and paths,
and screens cast a cool glow on desks.

Each building's label counts its agents that need you, that work, and that do neither, with the state shapes the rest of the window
uses. A building's label sits above the building, or beside it when the view leaves no room above, and never over it. **Labels** at the
bottom of the campus and of a building chooses what these labels say: **Compact** (the default) shows the name, the dot and the counts;
**Full** adds the building's projects, its last change and when an offline machine was last seen; **Needs you only** keeps only the
chips of agents that need you. A floor keeps its own **Labels** choice for its desks. An offline machine's label says **Offline** and how many agents it had. Its building shows a large padlock sign at its front, dark windows,
with grey floor lights, dark monitors and empty desks and gardens. A floor's label counts the same for its project. Its light strips
along the open front and under the windows pulse gently in amber when an agent there needs you. The amber stays steady with
**Pause motion** or reduced motion enabled. Floors where agents are working take the working colour.
On campus, a wide bar above a figure means the agent is working. It stays visible with motion paused.
At a desk, the line under
an agent's name shows its state and what it is doing, such as a request, the board task it took, or the first line of its latest chat
message. Otherwise it shows how long the agent has been in that state. Agents with nothing to do take a break in the garden,
and their desk label says so. On a floor, the board wall's label names the project board and counts its Backlog, Doing, Review and Done tasks in the colours of the wall's columns (the wall draws at most four cards a column); click it to open the board. Messages between machines go through **Your Agora**.
The **GitHub** building holds your projects' pull requests and issues.
Drag to orbit, scroll or pinch to zoom, or right-drag to pan. With the scene focused, arrow keys
also pan, Shift, Ctrl or ⌘ with the arrows turns the view, and + and − or Page Up and Page Down zoom; **Symbols and keys**
names these keys. Use **Full screen** to explore the campus at the size of your screen. Open an agent from its desk to use its normal controls and answer requests.

The panel beside the scene contains **Campus**, **Places** and **Messages**. Hover over a row to read it in full.
Choose **Hide the panel** to give the scene more room or **Show the panel** to bring it back.
This device remembers your choice. Until you choose, the panel starts hidden on narrow screens.
On a phone, tap the machine count below the scene to open or close the panel.

**Campus** shows how many buildings are online (and of how many, when one is not), working and idle agents, agents who need you, and work
in Backlog, Doing or Review. A building's and a floor's tag count the same way: the agents that need you, work, are idle
and have finished. Idle means on a break, with no task in progress, everywhere in Office; an agent idle while it holds a task is
listed under **Stalled** in Campus instead; at its desk it stands with its arms down and its head bent. An agent that finishes
stretches once, and its screen and the back of its monitor show a green tick. Pick a project to see its floors across machines.
Select any location to visit its floor, or open the shared board from the project summary.
The **Between buildings** list groups recent deliveries by direction. Select a row to trace
the latest delivery through the pneumatic network. Use **Messages** for individual messages.

The **GitHub** building opens the existing GitHub tracker for the selected project. After
the first successful read, new or updated pull requests and issues seen in later checks travel
from GitHub to the machine tracking that repository. Without a previous complete list, an
item first seen in a list may already have existed, so Office only announces confirmed
changes to items it already knew. In the GitHub building you can also select an online
workspace to read its local commit history. A local commit does not establish that it was
pushed. When the tracker offers **Add to task board**, it opens an investigation task for that
pull request or issue. Office shows the acknowledged task and traces its delivery to
a board on campus. Select **Open project board** to continue the existing assignment
workflow. When **Draft action** is available, a project owner can also save a private
GitHub action draft from the building. A draft stays in the queue until a separate
decision. Use `agora manual github` for binding setup and poll timing.

The board mirrors the project's shared tasks. New direct messages fly as paper planes within
a building or travel in pneumatic capsules through the hub between buildings. New task assignments
and delivered handoffs move as cards. A task delivery brings the recipient
to the board. The approval marker comes from the same state as **Needs you**. The cat walks through
the buildings and across the sorting pavilion's forecourt, looks around at stops, and naps on its
cushion by the meeting room. It gets up when an agent comes near. When nothing happens it dozes off at its next stop. When an agent
needs you, it walks over and waits beside that agent (on the campus, at the edge of the forecourt nearest that building), then goes
back to its round. The iguana rests in a habitat on the meeting table. A floor has nine desks. When it has more agents, the meeting
room becomes a hot-desk bench: every other agent stands there as a small figure in its colours, with its state on top, up to 96. The
"+N" on the floor counts the agents without a name tag. Select a figure to open its agent, which then takes a desk. Offline machines
stay in the directory. In dense scenes, use the directory to visit buildings, floors and desks beyond the ones displayed at first.

The campus has cutaway buildings around a sorting pavilion, planted paths and a reflecting pool.
The default view fits the buildings and grounds to the available space, including narrow panes.
The layout groups buildings into compact blocks as machines are added.
A building's roofline and materials help tell it apart from the others. Zoom into a floor to see
its oak flooring, standing desks, coffee bar, equipment cabinet and furnished meeting and reading
areas. The agent figures have different silhouettes by tool family. Their status markers and names show who is working or needs you.
Terminal, chat and Shell agents have different monitors and equipment at their desks. The scene
shows schematic screens and live status indicators. Open the agent to read its output.
See `docs/ux/screens/office-workstations-dark.png` and `docs/ux/screens/office-workstations-light.png`
for both themes.
Select an agent to see its figure up close. On a floor, figures move their arms and legs as they
walk around furniture, give one another room to pass, reach toward the keyboard while working, and raise a
hand when they reach the task board. The cat gives way in the aisle. Agents take turns visiting the same
board and using the lift. The platform docks before an agent steps on, and a light marks its current landing.
Soft shadows follow the figures across the office floor and garden terrace. On the terrace,
their height follows the lower foot as they walk.
Pausing motion or using the system's reduced-motion setting keeps the figures still.
The screens `docs/ux/screens/office-agent-work-dark.png` (a figure at work) and
`docs/ux/screens/office-agent-contact-light.png` (a figure in the garden) show them.

Idle agents with no active claim spread out on the garden paths. Buildings with more desks
open additional courts around an orchard, a flower bed and a fountain. The arrows mark the
one-way paths. Agents leave space for the walker ahead and wait for room before entering a court.
On the floor overview, their names stay at their desks. Select an agent to see them in the garden. An assignment, delivered
handoff, or change to a working state brings them back to their floor. Agents waiting
for your OK stay where you can find them. To find the agents resting in the garden, open **Places**
and choose **State → On a break**. The gardens use the same reported state for terminal and
structured agents. A trail marks the way back while the agent is in motion.
**Returning to work** under **Campus** and **Places** shows who is on the way and the task title when a
delivery started the trip. Select an agent there or in the scene to follow their route.
Drag to look elsewhere. **Reset view** resumes following.

Use **Places** to search across the campus. Press Enter to visit the first result, or use
**Needs you** to find agents waiting for you and **On a break** to find agents resting in the garden. On a floor, each agent in the
list says what it is doing under its name, as its desk label does. Click a floor or desk in the scene to inspect
it. The location bar returns to the floor, building, or campus. **Top view** looks straight
down. An agent's desk shows its workspace, branch, model and current assignments when
available. **Open project board** opens the shared board for the selected floor.

Select a floor and choose **Walk inside** to visit at eye level. Use WASD to move, use the
arrow keys to walk or turn, or hold the direction buttons. Drag the scene to look around.
Aim at a nearby desk or task board and press **E** or **Enter**, or click the interaction
prompt. Press **Esc** while the scene is focused or use **Leave walk** to return to the
overview. Walking uses deliberate input and also works when ambient motion is paused.

**Messages** shows recent messages, each headed by where it went: **In laptop** for a message that
stayed on one machine, **laptop → Studio** for one between machines. The **Messages** button counts new messages and changes since you last opened the panel.
Filter to the current location, visit either endpoint,
or select **Show route** to trace a direct message in the scene. The trace is an inspection
of an existing message. It does not send anything. Close the route to return to the
previous location.

Motion can be paused and follows the system's reduced-motion preference. The directory, boards
and recent messages also work with WebGL 2 unavailable.

## Rules when it is read

- Refused: not JSON; no integer `version` or no `root` of a known `type`; a split with another direction; a pane without a
  `panel`; a split inside a tab group; a `version` above 1 ("made by a newer version").
- At most 32 panes, and at most 6 levels from the root to a pane (the pane counted).
- Fixed quietly: ratios that are missing, of the wrong count or not positive are shared out equally, and ratios are scaled to sum
  to 1; an empty split or tab group is dropped; a split with one child becomes that child; a split inside a split of the same
  direction is merged into it; `active` is kept in range. No child gets less than 10 % when resized.
- The terminal client reads a file of at most 256 KiB; a larger one is refused before it is read.

## Example

Two agents side by side, the requests that wait under them.

```json agora-layout
{
  "version": 1,
  "root": {
    "type": "split",
    "direction": "column",
    "ratios": [0.7, 0.3],
    "children": [
      {
        "type": "split",
        "direction": "row",
        "ratios": [0.5, 0.5],
        "children": [
          { "type": "pane", "id": "p1", "panel": "agent", "bind": { "agent": "laptop/agent-1" } },
          { "type": "pane", "id": "p2", "panel": "agent", "bind": { "follow": "attention" } }
        ]
      },
      { "type": "pane", "id": "p3", "panel": "approvals" }
    ]
  }
}
```
