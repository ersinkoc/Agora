# Proposal: the left list as projects you add and remove (t-2298)

Status: **accepted by the maintainer on 2026-12-05** ("Evet, a"), built. Built: the grouped list, Pinned and Recent, No agents
yet, search, Add a project and Remove from list (t-2306; the list is kept on the hub, t-2305), and the one-click start, the menu's start
entries, the `a` key and the palette entry (t-2307: `apps/web/src/components/ProjectStart.tsx`, the usual agent in
`apps/web/src/net/projectStart.ts`, kept in this browser). The part that needs the hub is
[ADR-0157](../adr/0157-a-persons-project-list-is-kept-on-the-hub.md) (Accepted).

The request (the maintainer, 2026-12-05): add and remove projects, start an agent inside a project straight from the left list, and make
the list quicker to use, like the project list on the left of a desktop coding tool.

## Fixed order (#1283)

In the project view, the lock beside the filter keeps pinned and other projects in separate alphabetical groups.
Within each project running agents stay in start order, with agent id breaking ties. The browser remembers the choice.
Unlock to return to the default order by activity and urgency. Status marks and counts work in either order.

## What is there today

- The left list (`Explorer.tsx`) groups the live agents by machine, project, kind or state. It has a **Needs you** section on top, a
  search field, a project filter, a colour menu on project headings and a **+** on a machine row that opens the start window there.
- A project shows only while an agent of it runs. The Projects screen shows projects that a machine reports a folder of. Choosing a
  folder in the start window leaves no trace on the machine, so a project with no agent cannot stay in view and there is nothing to
  remove.
- Starting an agent takes the start window: machine, folder, kind, options and Start. That is four steps even when the person starts
  the same kind in the same folder every time.

## The proposal: a change to the existing list, not a new one

![The list, dark](screens/sidebar-projects-list-dark.png)
![The list, light](screens/sidebar-projects-list-light.png)

1. **Projects first.** The list opens grouped by project (the other groupings stay under Group by). On top is **Needs you**, as today.
   Below it come **Pinned** projects, then **Recent** ones, ordered by the last time something happened in them, those with a running
   agent first (round 3 close audit, t-4362). A project row shows
   its colour, its name, `×2` when it lives on several machines, and the counts of what needs you, what works and how many agents it
   has. It expands to its agents, drawn as the same two-line cards as today.

   Each group is one card (t-5122, the maintainer 2026-12-09: the groups ran together), in every grouping (machine, project, kind,
   state) and for Needs you, Other agents and Closed too: a quiet 1 px frame on the list's surface, the group's name and counts in a
   title band of a darker surface (surface-2) above its rows, 6 px between cards. Folded, the card is its band. In the window shell's
   Agents list (ADR-0024 Amendment B S5, the makeover mockup the maintainer approved 2026-12-17: no card inside a card) a group is a
   titled block instead, on the list's own surface with no frame; with more contrast asked for each group has its frame back.
   There **a group reads as one tree** (t-15767, the maintainer's choice of 2026-12-28, drawing B): the title has the group's mark in
   its colour (a machine's screen, a project's folder, a kind's logo, a state's mark), its agents stand about 16 px further in, and one
   1 px line in the text's colour at 26 % (contrast 2.0:1 on the dark ground, 1.7:1 on the light one) runs from the title's arrow to
   the last of them. A folded group and a group with one agent have none; ordinary rows have none of their own,
   and 6 px part two groups. Inside the same group, a helper stands immediately below the agent that started it, a step further in with a
   joining line, including Tiles and a person's card design. Nested helpers form one family; sorting and leader priority move
   the family together. Table joins families only when sorted by Agent, in both directions; every other column stays strictly sorted,
   flat and unfolded, with the starter named on each helper. A family takes the urgency of its most urgent visible member. A starter's arrow folds its helpers and counts what
   it can hide; a descendant that needs the person stays visible. Counts still describe the assigned agents and their own states.
   A heading is true of every agent below it: helpers never move to another state, project, kind or machine folder to join their starter.
   If the starter is in another group, missing, filtered or ended, the helper stays at top level in its own group and names that starter.
   Agents on different machines may join within the same project group; the machine grouping keeps every agent in its own folder.
   Needs you contains only agents that need the person. Removed projects keep their agents in Other agents. Every project row keeps its
   own agents, start control and menu. Family folds use a separate bounded device preference and never evict project folds.
   The old frame's Needs you section keeps its flat decision order; Other agents keeps the order of its roots. Kind and folder headings
   keep their previous order, including the kind ordering that already followed Needs you. Drawn indentation stops after three
   steps so a deep family remains readable on a phone; accessible levels keep the true depth. Folding follows the starter's identity.
   Family updates keep the focused control, an open back and an unfinished rename. A hidden helper's back closes; unfolding never reopens it.
   In the old frame, when a waiting copy disappears as its agent resumes work, focus in that copy's More returns to the ordinary row.
   A joined helper's ready-made face does not repeat "started by" while the branch shows that relationship; its accessible name and
   tooltip still name the starter. A helper at the top level or beyond the three drawn steps keeps the visible note. The person's
   saved card design keeps its chosen parent fields. A visible note yields before the name and stays whole in the tooltip.
   A family in Tiles occupies one full-width block; ordinary tiles continue after it. The starter aligns with ordinary root cards.
   Only the top-level starter has a quiet fold row below its card, with the total number of helpers. When folded, an amber count says
   how many descendants need the person; while open, their own cards say it. Older inner fold preferences never hide a descendant.
   The action's accessible name says how many can be hidden. A family containing only waiting agents has a plain summary instead.
   The row is 44 px on touch and the list's compact height with a pointer; its joining line begins below the summary.
   Open, a title counts what needs you and all its agents; folded, what works too; its tooltip has every count in words in both.
   Under a machine a project is a quiet button, not one more agent: it folds its agents and then shows the same counts as a title. Its
   folder becomes the arrow under the pointer and the keyboard; on a touch screen while it is folded. High contrast draws the line in
   the text's colour (`components/agentTree.css`).
   The project's colour stays on its folder icon, never a coloured side bar. Screens: `docs/ux/screens/sidebar-groups-{machine,project,
   kind,state}-{dark,light}.png` and the old frame's `sidebar-groups-old-project-{dark,light}.png` (`scripts/screenshots-sidebar-groups.mjs`,
   which also measures the groups and the line at 220, 288 and 390 px and with more contrast, in both frames, with nine projects and long names).
2. **A project with no agent stays.** It says "No agents yet" with a button that starts its usual agent.
3. **Search** finds projects and agents by name, machine or branch, as the filter does today. It opens every group while it has words, so
   a folded one hides no result; the folds are back when it is cleared.
4. **Add a project** sits at the foot of the list and in the header (a folder icon).

## Start an agent in a project with one click

![The project's menu, light](screens/sidebar-projects-menu-light.png)
![Starting, and a machine that is offline, dark](screens/sidebar-projects-starting-dark.png)

As built (the development page's demo machines):

![The built menu, dark](screens/sidebar-projects-start-menu-dark.png)
![Two starts on their way, light](screens/sidebar-projects-start-starting-light.png)

- **+ on the project row** (shown on hover or focus, always on a touch screen) starts the project's usual agent at once: the kind the
  person last started there, on the machine they last used for it, in the project's folder. Its tooltip names all three ("Start
  claude-code in web-shop on laptop"). It is the ordinary signed start (ADR-0052), with every default of the start window:
  - **Permissions** is always **Asks for permission**. Skipping them is never remembered or reused (ADR-0059).
  - The account is the machine's own choice.
  - No isolated working copy is made.
- **The first time** in a project, and whenever something is unclear, + opens the start window filled in with that project's machine
  and folder instead of starting. "Unclear" means: no kind started there yet, a device the machine does not trust, a folder the machine
  no longer finds, or a kind no longer installed.
- **While it starts**, a dashed card under the project says "Starting… · laptop" until the agent appears; a refusal replaces it with
  the reason in words.
- **A machine that is offline:** + uses another online machine the project is on, and the row's tooltip says which. With none, + is
  off and the project says "build is offline", with a one-click "Use laptop" when the project has another machine.
- **⋯ on the project row** opens its menu:
  - **Start an agent in web-shop**, one entry per installed kind, the usual one ticked. A kind the machine lacks is shown dimmed
    with "not on laptop".
  - **On**: the project's machines.
  - **More options…**: the start window, filled in.
  - **Pin** or **Unpin**, **Colour** (today's colour menu) and **Remove from list**.
- **Keyboard:** on a focused project row, Enter opens or folds it, `a` starts the usual agent (as +), and the context-menu key or
  Shift+F10 opens ⋯.
  - `a` is a new list-context command `project.start-here`. No list-context key uses `a` today (`docs/ux/keybindings.md`), and the
    person can change it in Settings → Keyboard.
  - The command palette gains "Start an agent in <project>" for each project in the list.

## Add and remove

![Add a project, light](screens/sidebar-projects-add-light.png)
![Remove from the list, dark](screens/sidebar-projects-remove-dark.png)

- **Plan limits…** asks before discarding changes to routes or sharing. **Keep editing** is focused.
  Pressing Escape in the question returns to the form.
- **Add a project:** choose the machine, then the folder. The folder is a known folder in one click, a typed path, or **Browse
  folders**, exactly as in the start window, with the same signed folder check. The machine's answer (folder, branch, Git or not)
  shows before anything is added. **Pin it to the top** is optional. **Add project** puts it in the list on every device of the
  person. Nothing on the machine changes, and no agent starts. A project the person starts an agent in from this window is added the
  same way. When this browser needs trust, **Devices and trust** closes the dialog and opens that setting.
  If you close the dialog, or the page it stands on goes, reopening it restores the machine, path and pin choice until this window signs
  out. Clear the path or add the project to forget the draft. A folder stays with the machine it was typed for: while that machine is
  offline it stays in the choice, marked so, and the folder can be read but not checked.
  Signing out, another person or hub, and the removal of this browser's device forget it too. Only the words are kept, so they may
  outlive a change of device: the person has to select the folder again for the signed check. The link never grants trust.
  The owner's known folder rows have an × (**Forget**), after a question, as in the start window (ADR-0157 Amendment B).
- **Remove from list** takes the project out of the person's list. It never deletes files, never stops an agent, never changes the
  board.
  - With no agent running in it, it goes at once, and a short "Removed web-shop · Undo" line stays for a few seconds.
  - With agents running, it asks first, with **Keep it** as the focused answer. The project's agents stay listed under **Other
    agents** until they end.
  - An agent that needs you always shows in Needs you, whatever the list says.
- **The window shell's other project lists follow the same list** (t-5494). Board's projects and Home's Projects show no removed
  project (`local:` folder keys included), put pinned ones first, and give each row the same ⋯ (Pin or Unpin, Colour, Plan limits…, Remove from list, with the same
  question and Undo). The Agents list's project picker offers no removed project. "All projects" on Board, the Map tab, and 3D Office leave removed ones out (their running agents still show under **Other agents**). Projects with no running agent, no open card, and no workspace on a connected machine sit under a collapsed **Quiet projects** group in Board and Map, each with **Remove**.
  - **Putting a project back:** Undo while its line shows; **Add a project** on its folder; Board's, Map's, or 3D Office's **Removed** group, folded at
    first and shown only while one of the person's removed projects has a board, with **Put back** on each; or the board itself
    while it is the one shown (a project removed while its board was open), which says "Not in your list" with **Put back**. Put
    back is a change of its own, newer than the removal, so the person's other devices take it back too.
  - **Usage and Changes still list every project.** They report the tokens agents used and the files they changed, and hiding a
    removed project's changes would hide work nobody has reviewed yet. Usage also groups projects by name, not by id.

## Narrow windows

![Under 1024 px, light](screens/sidebar-projects-narrow-light.png)

Under 1024 px the list stacks above the panes, as today (up to about a third of the window). + and ⋯ are always shown on a touch
screen. The footer's **Add a project** moves into the header's folder button to keep rows for projects.

## What is kept where

| What | Where | Why |
| --- | --- | --- |
| The projects in the list, their folders, pinned or not, removal marks | the hub, per person (`UserSettings` key `projects`, [ADR-0157](../adr/0157-a-persons-project-list-is-kept-on-the-hub.md)); the browser when the hub is older | the same list on the person's laptop, phone and second browser |
| The kind and machine last used per project, folded projects (and the other groupings' folded groups, `agora.agentsList.folded.v1`: they stay folded after another place, a folded side area and a reload, until the person opens them), the list's height on a narrow window | this browser only (as launch settings are today) | they are habits of a device |
| The list's view (Line, Card, Detailed, or the card designs), and whether agents at work are in detail | the browser, `fleet.listView.v1` ([agent-cards.md](agent-cards.md) section 8) | how much of the screen a row takes is a choice for this screen |
| The projects themselves: folders, boards, teams, agents | unchanged: the machines and the hub | the list is a view and changes none of them |

Nothing here needs a node change or a new protocol message. The hub change is one more key in its closed set of `UserSettings` keys,
the same shape of change as `agent_names`. Because it changes what a published message accepts, it waits for the maintainer's OK on
ADR-0157. Without it, the list still works per browser.

## Who sees what

- **A viewer** (ADR-0106) has the list of the projects they were given, with no +, no "Start an agent" entries and no Add.
- **A member** has + only on projects whose machines let them start agents (the start window's rule today).
- **The owner** has everything above.

## Words

Project, Add a project, Remove from list, Pin to the top, Pinned, Recent, Other agents, No agents yet, Start an agent in <project>,
Starting…, More options…, "<machine> is offline", Use <machine>. The text never says workspace, checkout, node or hub. The strings go
to `locales/en` and `locales/tr` when it is built.

## Screens

All twelve, desktop and narrow, dark and light:
`docs/ux/screens/sidebar-projects-{list,menu,starting,add,remove,narrow}-{dark,light}.png`. They are drawn from a mockup made of the
real widget kit and design tokens. The checks in it (UI words only, nothing scrolls sideways) passed for every frame.
The built start, its menu and two starts on their way, dark and light:
`docs/ux/screens/sidebar-projects-start-{menu,starting}-{dark,light}.png`, written by `scripts/screenshots-sidebar-projects-start.mjs`
against the app itself, with the same checks.

## Agent card themes

**View → Card designs…** beside the agent filter opens a gallery ([agent-cards.md](agent-cards.md) section 8 has the views). **Agent card designs** in the command palette or under **Settings → Appearance** opens the same editor, even with the list hidden. Classic is the two-line row of before the views. A design chosen here is drawn at once, in place of the view. The other designs change the live
cards inside each group. They leave the group order, helper tree, search and restart controls alone.
Closed keeps its compact rows unless the matching design includes **Exit code** or **Time since exit**.
**Run summary** includes both. Run time stops at exit. Only a positive program exit code appears, never a signal number.
**Machine resources** shows open terminals, local service memory (not the agent’s memory) and the last report from that machine.
**Overdue changes** pairs the file and commit counts with the age of the oldest held change and the time ahead of the remote when available.
**Tool timer** shows the duration of the current activity while the agent is working. **Context budget** subtracts used tokens from the reported context window, down to zero. **Session controls** counts available models, modes, commands and editable settings. A setting that replaces a model or mode picker takes precedence. The host program appears when an agent runs inside another program. **Waiting messages** shows why unread messages are waiting when the machine reports a reason. Missing values collapse.

Search the gallery by design name, field, border, spacing, logo or vertical label. Each word must match. Filter by configured line count or choose **My designs** for saved designs and drafts. Filters leave the selection unchanged. Pin designs to move them to the top without selecting them. Choose **Pinned** to see only those designs. Apply saves pins in this browser and Cancel discards pending changes. Design files omit pins.
**Compare** shows two editable designs with the same sample or live data, side by side or stacked on narrow screens. Pick a width limit and see which configured fields are unique to each, including vertical labels. Choosing a design returns to the editor. Apply saves it.
Choose samples, a live agent or a closed agent for the preview. The editor uses the width of the list when it opened.
Choose a frame, background, logo and vertical label, then up to three fields on each of six lines. Select a slot
to search field names and values or show only fields available for this agent. Selecting a field already in use
moves or swaps it. The name stays on the card. Empty facts
collapse, and a request can add a line so that even a compact card shows what needs attention. In every design, a plan limit warning gets its own line below the card details. State and permission
marks stay visible. Every design fits a 320 px phone and forced colours (t-10761): a vertical label runs the card's whole height and
makes a short card taller rather than cut its word, the state word never gives way to the name, and a context bar keeps a visible fill. Switching designs keeps drafts while the editor is open. Use a line’s arrows to move all its fields together, including the name. **Undo** and **Redo** work separately for each design and keep up to 50 steps while the editor is open. Editing the name counts as one step until focus leaves the input. **Reset edits** restores just the selected design and can itself be undone. Closing the editor clears the history.
Saving keeps all edits and applies the selected design. This browser stores design names, layouts and state assignments.
Cancel discards pending edits and removals. Each save merges only edited and explicitly removed designs with the
latest browser data. When another window has changed the same design, saving stops with a warning. A failed
write leaves the editor open. The gallery holds up to 100 custom designs and skips malformed entries on load.
On a phone only the gallery scrolls sideways. The title and actions stay in view.

**By state** previews a separate design for Working, Needs you, Idle, Finished and Unknown. Try suggested designs
or choose any preset, custom design or Classic for each state. Default follows the first matching assignment below.
Choose Done, then apply in the editor. Clearing assignments or removing a linked design restores the default for
the affected states. Changes to different states merge across tabs. Conflicting assignments show a warning.
State assignments stay in this browser and are excluded from exported files.

From a live row, choose **⋯ → Choose card design** to preview and apply assignments directly for that agent, its project or its machine. This leaves the gallery default unchanged.

**Agent & group** lets you select a live agent and choose designs for that agent, its project and its machine.
The first match wins in this order — state, agent, project, machine, gallery selection. Classic is an explicit choice.
The preview shows the winning design. A project assignment follows the same project across machines. A machine
assignment follows the enrolled machine, even if another machine has the same display name. A missing project or
machine identity hides that selector. The editor saves assignments by ID in this browser and omits them from
design files. Clear all removes even assignments for agents that are no longer in the list.

Line spacing can be compact, normal or relaxed. Choose a field to emphasize, such as the number, role or branch.
The emphasis follows that field when moved and clears when the field is removed.

**Import and export** in the editor header downloads the selected design including pending edits or a backup of all
saved custom designs. The Classic layout is built in and cannot be exported. A JSON file contains only design names
and layout settings. No agent data or session titles are read for the file. Check your design names before sharing.
Import accepts a card design file up to 128 KiB. Each design becomes a separate draft, even when its name already
exists. Review the drafts and save or cancel. An invalid design rejects the entire file without changing the gallery.

The agent's ⋯ menu offers team roles on the same eligible boards as the leader action. Each change needs confirmation.
Remove leadership first to give that agent a different role. A role grants no permissions.

With Session title in the layout, an owner can ask for the title from ⋯ on a live agent. This uses the existing signed
earlier-session query (ADR-0154) for that folder, kind and account. A title may contain part of the first prompt.
Only one matching running conversation can supply it. It stays in the current list for that run, outside saved designs.
Task and lease details come from visible boards. File counts belong to the folder and may include other agents' changes.
